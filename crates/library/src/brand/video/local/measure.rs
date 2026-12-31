use super::super::{Kind, Measure, Review};
use super::{
    Decoder, Package, Result, Sample, Trial, Typeface,
    pixels::{self, Color, Ink},
};
use image::RgbImage;
use std::{collections::HashSet, sync::atomic::AtomicBool};

pub struct Analysis {
    pub review: Review,
    /// One result per observation, indexed by its stable key.
    pub items: Vec<Measured>,
}

pub struct Measured {
    pub key: String,
    pub scenes: usize,
    pub unresolved: bool,
    pub properties: Vec<Property>,
    pub trial: Option<Trial>,
}

#[derive(Debug, PartialEq)]
pub enum Value {
    Fill(String),
    Size(f32),
    Center([f32; 2]),
    Width(f32),
}
#[derive(Debug, PartialEq)]
pub enum Status {
    Measured,
    Estimated,
    NeedsReview,
}
pub struct Property {
    pub measure: Measure,
    pub value: Option<Value>,
    pub status: Status,
    pub reason: &'static str,
}

struct Reading {
    fill: Option<Color>,
    center: Option<[f32; 2]>,
    width: f32,
    ink: Option<Ink>,
}

fn read(rgb: &RgbImage, s: &Sample, bounds: [f64; 4], kind: Kind) -> Reading {
    let [mut x, mut y, mut w, mut h] = s.project(bounds);
    let [cw, ch] = s.original.map(|n| n as f32);
    let mut r = Reading {
        fill: None,
        center: None,
        width: w as f32 / cw,
        ink: None,
    };
    if kind == Kind::Mark {
        r.center = Some([
            (x as f32 + w as f32 / 2.) / cw,
            (y as f32 + h as f32 / 2.) / ch,
        ]);
        return r;
    }
    if kind == Kind::Text {
        let [l, t, rw, rh] = s.region.unwrap_or([0, 0, s.original[0], s.original[1]]);
        let pad = (h / 8).clamp(2, 24);
        let right = (x + w + pad).min(l + rw);
        let bottom = (y + h + pad).min(t + rh);
        x = x.saturating_sub(pad).max(l);
        y = y.saturating_sub(pad).max(t);
        w = right - x;
        h = bottom - y;
    }
    if kind == Kind::Note || w * h > 2_000_000 {
        return r;
    }
    let patch = image::imageops::crop_imm(rgb, x, y, w, h).to_image();
    let pixels = patch.as_raw().as_chunks::<3>().0;
    if kind == Kind::Text {
        if let Some(ink) = pixels::ink(pixels, w as usize) {
            r.fill = Some(ink.fill);
            r.center = Some([
                (x as f32 + ink.center[0]) / cw,
                (y as f32 + ink.center[1]) / ch,
            ]);
            r.width = ink.width as f32 / cw;
            r.ink = Some(ink);
        }
    } else {
        r.fill = pixels::solid(pixels);
    }
    r
}

fn stable_color(hits: &[Reading]) -> Option<Color> {
    let colors = hits.iter().map(|r| r.fill).collect::<Option<Vec<_>>>()?;
    let median = pixels::median(&colors);
    colors
        .iter()
        .all(|&p| pixels::distance(p, median) <= 12)
        .then_some(median)
}

fn spread(xs: impl Iterator<Item = f32>) -> f32 {
    let (a, b) = xs.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    });
    b - a
}

fn stable_center(hits: &[Reading]) -> Option<[f32; 2]> {
    let centers = hits.iter().map(|r| r.center).collect::<Option<Vec<_>>>()?;
    for axis in 0..2 {
        if spread(centers.iter().map(|p| p[axis])) > 0.03 {
            return None;
        }
    }
    if spread(hits.iter().map(|h| h.width)) > 0.02 {
        let drift = spread(centers.iter().map(|p| p[0]));
        for side in [-0.5, 0.5] {
            let edge = spread(
                hits.iter()
                    .zip(&centers)
                    .map(|(r, p)| p[0] + r.width * side),
            );
            if drift > 0.006 && edge < drift * 0.5 {
                return None;
            }
        }
    }
    Some(std::array::from_fn(|a| {
        centers.iter().map(|p| p[a]).sum::<f32>() / centers.len() as f32
    }))
}

fn trial(
    font: &Typeface<'_>,
    canvas: [u32; 2],
    hits: &[Reading],
    center: Option<[f32; 2]>,
    fill: Option<Color>,
) -> Option<Trial> {
    let mut ink = hits
        .iter()
        .map(|r| r.ink.as_ref())
        .collect::<Option<Vec<_>>>()?;
    ink.sort_by_key(|r| r.height);
    let mid = ink[ink.len() / 2];
    if ink
        .iter()
        .any(|r| !r.single || (r.height as f32 / mid.height as f32 - 1.).abs() > 0.15)
    {
        return None;
    }
    font.trial(
        canvas,
        mid.height as f32,
        mid.density,
        center.unwrap_or([0.5, 0.5]),
        fill.unwrap_or([255; 3]),
    )
}

impl Package<'_> {
    /// Validate first. Re-decode each distinct approved original at most once,
    /// retaining only the measurements. Never trust measured values from a reply.
    pub fn measure(&self, raw: &str, font: &Typeface<'_>, stop: &AtomicBool) -> Result<Analysis> {
        let review = self.review(raw)?;
        let session = self.session;
        let decoder = Decoder::new(&session.binary, stop);
        decoder.active()?;
        let mut readings: Vec<Vec<Reading>> = review.items.iter().map(|_| Vec::new()).collect();
        let mut scenes = vec![HashSet::new(); review.items.len()];
        let mut seen = HashSet::new();
        for image in &session.images {
            let t = image.at_us;
            if !seen.insert(t) {
                continue;
            }
            let mut frame = None;
            for s in session.images.iter().filter(|s| s.at_us == t) {
                for (i, item) in review.items.iter().enumerate() {
                    let Some(e) = item.evidence.iter().find(|e| e.sample == s.id) else {
                        continue;
                    };
                    decoder.active()?;
                    scenes[i].insert(s.scene);
                    if item.kind == Kind::Note {
                        continue;
                    }
                    if frame.is_none() {
                        let (_, rgb) = decoder.frame(&session.source, t..t + 1)?;
                        if [rgb.width(), rgb.height()] != s.original {
                            return Err("The original has changed.");
                        }
                        frame = Some(rgb);
                    }
                    readings[i].push(read(frame.as_ref().unwrap(), s, e.bounds, item.kind));
                }
            }
        }

        let mut items = Vec::new();
        for (i, item) in review.items.iter().enumerate() {
            decoder.active()?;
            let n = scenes[i].len();
            let unresolved = review
                .question
                .as_ref()
                .is_some_and(|q| q.options.contains(&item.key));
            let hits = &readings[i];
            let qualified = n >= 2 && !unresolved && !hits.is_empty();
            let fill = if qualified && item.measure.contains(&Measure::Fill) {
                stable_color(hits)
            } else {
                None
            };
            let center = if qualified && item.measure.contains(&Measure::Center) {
                stable_center(hits)
            } else {
                None
            };
            let trial = if qualified && item.measure.contains(&Measure::Size) {
                trial(font, session.images[0].original, hits, center, fill)
            } else {
                None
            };
            let mut properties = Vec::new();
            for &measure in &item.measure {
                let (value, reason) = match measure {
                    Measure::Fill => (
                        fill.map(|[r, g, b]| Value::Fill(format!("#{r:02X}{g:02X}{b:02X}"))),
                        "Low contrast, mixed or inconsistent fill.",
                    ),
                    Measure::Center => {
                        (center.map(Value::Center), "Cannot confirm a stable center.")
                    }
                    Measure::Width => (
                        (qualified && spread(hits.iter().map(|r| r.width)) <= 0.03).then(|| {
                            Value::Width(
                                hits.iter().map(|h| h.width).sum::<f32>() / hits.len() as f32,
                            )
                        }),
                        "Inconsistent mark widths.",
                    ),
                    Measure::Size => (
                        trial.as_ref().map(|s| Value::Size(s.estimated_size)),
                        "Check font coverage, line count and ink height.",
                    ),
                };
                let (status, reason) = if unresolved {
                    (Status::NeedsReview, "Choose the identity first.")
                } else if n < 2 {
                    (Status::NeedsReview, "Only one independent scene.")
                } else if value.is_none() {
                    (Status::NeedsReview, reason)
                } else if item.kind == Kind::Mark {
                    (
                        Status::Estimated,
                        "Reference only. Use the original logo file.",
                    )
                } else if measure == Measure::Size {
                    (Status::Estimated, "Fit with the displayed trial font.")
                } else {
                    (Status::Measured, "Consistent across sampled scenes.")
                };
                properties.push(Property {
                    measure,
                    value,
                    status,
                    reason,
                });
            }
            items.push(Measured {
                key: item.key.clone(),
                scenes: n,
                unresolved,
                properties,
                trial,
            });
        }
        session.source.check()?;
        decoder.active()?;
        Ok(Analysis { review, items })
    }
}
