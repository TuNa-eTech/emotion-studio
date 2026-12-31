//! Local video evidence. Everything is owned by the caller's session, never
//! persisted, sent to a provider, or attached to a project by this module.
mod decode;
mod measure;
mod pixels;
mod select;
mod type_sample;
pub use measure::{Analysis, Measured, Property, Status, Value as Reading};
pub use type_sample::{Line, Trial, Typeface};
mod source;
#[cfg(test)]
mod tests;

use super::{Packet, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use decode::Decoder;
use image::{RgbImage, imageops};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub use source::Source;

const SKILL: &str =
    include_str!("../../../project-template/.agents/skills/brand-kit-from-video/SKILL.md");
const CONTRACT: &str = include_str!(
    "../../../project-template/.agents/skills/brand-kit-from-video/references/contract.md"
);
const BUDGET: &str = "Request exceeds the byte budget. Remove samples or resize before review.";

pub struct Sample {
    pub id: String,
    pub at_us: u64,
    pub timeline: Option<u32>,
    pub scene: usize,
    pub png: Vec<u8>,
    pub size: [u32; 2],
    pub original: [u32; 2],
    // Crop in upright original pixels, never a second independent scene.
    fingerprint: Vec<u8>,
    region: Option<[u32; 4]>,
}

impl Sample {
    pub fn crop(&self) -> Option<[u32; 4]> {
        self.region
    }
    fn description(&self) -> Value {
        json!({"id":self.id,"scene":format!("C{}",self.scene),"atMs":self.at_us/1000,
        "width":self.size[0],"height":self.size[1]})
    }

    // Normalize after projection. A zoom on lettering is not a larger text style.
    fn project(&self, [x, y, w, h]: [f64; 4]) -> [u32; 4] {
        let [left, top, width, height] =
            self.region
                .unwrap_or([0, 0, self.original[0], self.original[1]]);
        let axis = |start: f64, span: f64, n: u32| {
            let a = ((start * f64::from(n)).floor() as u32).min(n - 1);
            let b = (((start + span) * f64::from(n)).ceil() as u32).clamp(a + 1, n);
            (a, b - a)
        };
        let (x, w) = axis(x, w, width);
        let (y, h) = axis(y, h, height);
        [x + left, y + top, w, h]
    }
}

pub struct Session {
    source: Source,
    binary: PathBuf,
    cuts: Vec<u64>,
    next: usize,
    images: Vec<Sample>,
}

pub struct Package<'a> {
    session: &'a Session,
    packet: Packet,
    request: Value,
    bytes: Vec<u8>,
}

impl Package<'_> {
    pub fn request(&self) -> &Value {
        &self.request
    }
    /// Exact local envelope including instructions, JSON and base64 PNGs.
    /// A future transport must also enforce its own final encoded limit.
    pub fn bytes(&self) -> Result<&[u8]> {
        self.session.source.check()?;
        Ok(&self.bytes)
    }
    pub fn review(&self, raw: &str) -> Result<super::Review> {
        self.session.source.check()?;
        self.packet.review(raw)
    }
}

fn png(rgb: &RgbImage) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut e = png::Encoder::new(&mut bytes, rgb.width(), rgb.height());
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()
        .and_then(|mut writer| writer.write_image_data(rgb.as_raw()))
        .map_err(|_| "Could not encode sample.")?;
    Ok(bytes)
}

impl Session {
    /// Blocking worker entry. Progress (0,0) denotes the low-resolution scan.
    pub fn prepare(
        binary: &Path,
        source: Source,
        stop: &AtomicBool,
        mut progress: impl FnMut(usize, usize),
    ) -> Result<Self> {
        if source.range.is_empty() || source.range.end - source.range.start > 300_000_000 {
            return Err("Choose a video segment up to five minutes.");
        }
        let decoder = Decoder::new(binary, stop);
        progress(0, 0);
        let (times, data) = decoder.scan(&source)?;
        let picks = select::choose(&times, &data);
        if picks.times.is_empty() {
            return Err("No clear frames. Choose another segment.");
        }
        let mut session = Self {
            source,
            binary: binary.into(),
            cuts: picks.cuts,
            images: Vec::new(),
            next: 1,
        };
        let total = picks.times.len();
        for (i, t) in picks.times.into_iter().enumerate() {
            progress(i, total);
            let (_, rgb) = decoder.frame(&session.source, t..t + 1)?;
            session.push(t, rgb, None, stop)?;
        }
        progress(total, total);
        decoder.active()?;
        session.source.check()?;
        Ok(session)
    }

    pub fn samples(&self) -> &[Sample] {
        &self.images
    }
    pub fn remove(&mut self, id: &str) {
        let parent = self
            .images
            .iter()
            .find(|s| s.id == id && s.region.is_none())
            .map(|s| s.at_us);
        self.images
            .retain(|s| s.id != id && Some(s.at_us) != parent)
    }
    /// Add the first decodable frame at or after the chosen source time.
    pub fn add(&mut self, ms: u64, stop: &AtomicBool) -> Result<()> {
        let t = ms.saturating_mul(1000);
        let d = Decoder::new(&self.binary, stop);
        let (pts, rgb) = d.frame(&self.source, t..self.source.range.end)?;
        if self
            .images
            .iter()
            .any(|s| s.at_us == pts && s.region.is_none())
        {
            return Err("This frame is already included.");
        }
        self.push(pts, rgb, None, stop)
    }

    pub fn detail(&mut self, id: &str, bounds: [f64; 4], stop: &AtomicBool) -> Result<()> {
        let [x, y, w, h] = bounds;
        if !(x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1. && y + h <= 1.)
            || self.images.iter().filter(|s| s.region.is_some()).count() >= 2
        {
            return Err("Choose up to two in-frame details.");
        }
        let sample = self
            .images
            .iter()
            .find(|s| s.id == id && s.region.is_none())
            .ok_or("Choose a full sample.")?;
        let region = sample.project(bounds);
        let t = sample.at_us;
        let (_, rgb) = Decoder::new(&self.binary, stop).frame(&self.source, t..t + 1)?;
        self.push(t, rgb, Some(region), stop)
    }

    fn push(
        &mut self,
        t: u64,
        rgb: RgbImage,
        region: Option<[u32; 4]>,
        stop: &AtomicBool,
    ) -> Result<()> {
        if self.images.len() >= 12 {
            return Err("Remove a sample before adding another.");
        }
        let original = [rgb.width(), rgb.height()];
        if self.images.iter().any(|s| s.original != original) {
            return Err("Video dimensions changed within the segment.");
        }
        // A manually chosen frame may fall between the actual cut and
        // its first scan sample. Compare full images before taking a crop.
        let fingerprint = imageops::resize(&rgb, 32, 18, imageops::FilterType::Triangle).into_raw();
        let scene = self
            .images
            .iter()
            .find(|s| {
                s.at_us == t
                    || s.fingerprint
                        .iter()
                        .zip(&fingerprint)
                        .map(|(a, b)| usize::from(a.abs_diff(*b)))
                        .sum::<usize>()
                        <= 6 * fingerprint.len()
            })
            .map_or_else(|| 1 + self.cuts.partition_point(|&at| at <= t), |s| s.scene);
        let mut rgb = match region {
            Some([x, y, w, h]) => imageops::crop_imm(&rgb, x, y, w, h).to_image(),
            None => rgb,
        };
        // Keep even noisy square images below Harness's 2 MiB PNG limit.
        // Shrink before preview, never during serialization.
        let longest = rgb.width().max(rgb.height());
        let side = if rgb.width().min(rgb.height()) * 960 > 675 * longest {
            800
        } else {
            960
        };
        if longest > side {
            let scale = |n: u32| ((n * side + longest / 2) / longest).max(1);
            rgb = imageops::resize(
                &rgb,
                scale(rgb.width()),
                scale(rgb.height()),
                imageops::FilterType::Triangle,
            );
        }
        let sample = Sample {
            id: format!("S{}", self.next),
            at_us: t,
            timeline: self.source.timeline_frame(t),
            scene,
            fingerprint,
            png: png(&rgb)?,
            size: [rgb.width(), rgb.height()],
            original,
            region,
        };
        if sample.png.len() > 2 * 1024 * 1024 {
            return Err(BUDGET);
        }
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Video analysis stopped.");
        }
        self.source.check()?;
        self.images.push(sample);
        self.next += 1;
        Ok(())
    }

    /// Freeze the displayed samples. A borrowed package cannot outlive a
    /// selection change. New approvals get a fresh opaque session identifier.
    pub fn package(&self, mut request: Value, limit: usize) -> Result<Package<'_>> {
        self.source.check()?;
        let fields = request.as_object_mut().ok_or("Expected request options.")?;
        if fields.keys().any(|k| {
            !matches!(
                k.as_str(),
                "mode" | "intent" | "language" | "revision" | "targets" | "name"
            )
        }) {
            return Err("The host supplies source and session metadata.");
        }
        let range = &self.source.range;
        fields.insert(
            "rangeMs".into(),
            json!([range.start / 1000, range.end.div_ceil(1000)]),
        );
        fields.insert("session".into(), json!(crate::dna::uid()));
        fields.insert("schema".into(), json!("brand-video.v1"));
        fields.entry("revision").or_insert(json!(1));
        fields.insert(
            "samples".into(),
            Value::Array(self.images.iter().map(Sample::description).collect()),
        );
        let packet = Packet::parse(&request.to_string())?;
        let encoded: usize = self
            .images
            .iter()
            .map(|i| i.png.len().div_ceil(3) * 4)
            .sum();
        if encoded > limit {
            return Err(BUDGET);
        }
        let images = self
            .images
            .iter()
            .map(|s| json!({"id":s.id,"pngBase64":STANDARD.encode(&s.png)}))
            .collect::<Vec<_>>();
        let bytes = serde_json::to_vec(
            &json!({"skill":SKILL,"contract":CONTRACT,"request":request,"images":images}),
        )
        .map_err(|_| "Could not encode request.")?;
        if bytes.len() > limit {
            return Err(BUDGET);
        }
        Ok(Package {
            session: self,
            packet,
            request,
            bytes,
        })
    }
}
