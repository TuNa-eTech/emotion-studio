use super::*;
use crate::services::{
    eleven::{self, valid_id},
    failure,
};
use std::fmt::Write;
const BASE: &str = "https://api.elevenlabs.io/v1";
pub struct Eleven;

pub fn catalog(models: &[eleven::Model], voices: &[eleven::Voice]) -> Catalog {
    let mut c = Catalog::default();
    for m in models {
        c.offers.push(Offer::new(Task::Speech, &m.id, true, 1));
        if matches!(m.id.as_str(), "eleven_v3" | "eleven_v4") {
            c.offers.push(Offer::new(Task::Dialogue, &m.id, true, 10));
        }
    }
    for v in voices {
        c.voices.insert(v.voice_id.clone(), v.label().into());
    }
    c.offers.extend([
        Offer::new(Task::Sound, "eleven_text_to_sound_v2", false, 0),
        Offer::new(Task::Music, "music_v2_5", false, 0),
        Offer::new(Task::Transcribe, "scribe_v2", true, 0),
        Offer::new(Task::Align, "forced-alignment", true, 0),
    ]);
    c
}

fn post(key: &str, path: &str, payload: Value) -> Answer<(Output, Vec<u8>)> {
    read(
        client()
            .post(format!("{BASE}/{path}"))
            .header("xi-api-key", key)
            .send_json(payload)
            .map_err(failure)?,
    )
}

pub fn legacy_speech(
    key: &str,
    model: &str,
    voice: &str,
    words: &str,
) -> Answer<(Vec<u8>, String)> {
    let (o, b) = post(
        key,
        &format!("text-to-speech/{voice}?output_format=mp3_44100_128"),
        json!({"text":words,"model_id":model}),
    )?;
    Ok((b, o.request_id))
}

fn upload(key: &str, r: &Request, a: Audio) -> Answer<(Output, Vec<u8>)> {
    let (path, field, value) = if r.capability == Task::Align {
        ("forced-alignment", "text", &r.input.text)
    } else {
        ("speech-to-text", "model_id", &r.target.model)
    };
    let boundary = format!("studio{}", digest(&a.bytes));
    if value.contains(&boundary) {
        return Err("Invalid multipart text".into());
    }
    let mut data=format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.{}\"\r\nContent-Type: {}\r\n\r\n",a.mime.trim_start_matches("audio/"),a.mime).into_bytes();
    data.extend_from_slice(&a.bytes);
    data.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    read(
        client()
            .post(format!("{BASE}/{path}"))
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .header("xi-api-key", key)
            .send(data.as_slice())
            .map_err(failure)?,
    )
}

fn timestamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
// Preserve speech timing rather than estimating it from the length of the script.
pub(super) fn captions(data: &Value) -> String {
    let a = &data["alignment"];
    let mut spans = vec![];
    if let Some(chars) = a["characters"].as_array() {
        for (i, c) in chars.iter().enumerate() {
            spans.push((
                c,
                &a["character_start_times_seconds"][i],
                &a["character_end_times_seconds"][i],
            ));
        }
    } else if let Some(words) = data["words"].as_array() {
        for v in words {
            spans.push((&v["text"], &v["start"], &v["end"]))
        }
    }
    let (mut s, mut line, mut start, mut end) = (String::new(), String::new(), 0, 0);
    let flush = |s: &mut String, line: &mut String, start: u64, end: u64| {
        if end >= start + 50 && !line.trim().is_empty() {
            let _ = writeln!(
                s,
                "{} --> {}\n{}\n",
                timestamp(start),
                timestamp(end),
                line.trim().replace(['\r', '\n'], " ")
            );
        }
        line.clear()
    };
    for (word, t0, t1) in spans {
        let (Some(word), Some(t0), Some(t1)) = (word.as_str(), t0.as_f64(), t1.as_f64()) else {
            continue;
        };
        if !(0.0..86400.).contains(&t0) || t1 < t0 || t1 > 86400. {
            continue;
        }
        let p = (t0 * 1000.).round() as u64;
        if !line.is_empty()
            && (p > end + 480 || (p >= start + 2500 && word.trim().is_empty()) || p >= start + 4200)
        {
            flush(&mut s, &mut line, start, end.min(p));
        }
        if line.is_empty() {
            start = p
        }
        line.push_str(word);
        end = (t1 * 1000.).round() as u64;
    }
    flush(&mut s, &mut line, start, end);
    s
}

impl Adapter for Eleven {
    fn id(&self) -> &'static str {
        "elevenlabs"
    }
    fn title(&self) -> &'static str {
        "ElevenLabs"
    }
    fn discover(&self, key: &str) -> Answer<Catalog> {
        let c = eleven::load(key)?;
        Ok(catalog(&c.models, &c.voices))
    }
    fn generate(&self, key: &str, r: &Request, a: Option<Audio>) -> Answer<Output> {
        let i = &r.input;
        let model = &r.target.model;
        let (mut out, body) = match r.capability {
            Task::Speech if valid_id(&i.voice) => {
                let suffix = if i.timing { "/with-timestamps" } else { "" };
                post(
                    key,
                    &format!(
                        "text-to-speech/{}{suffix}?output_format=mp3_44100_128",
                        i.voice
                    ),
                    json!({"text":i.text,"model_id":model}),
                )?
            }
            Task::Dialogue => {
                let inputs: Vec<_> = i
                    .turns
                    .iter()
                    .map(|t| json!({"text":t.text,"voice_id":t.voice}))
                    .collect();
                post(
                    key,
                    if i.timing {
                        "text-to-dialogue/with-timestamps"
                    } else {
                        "text-to-dialogue"
                    },
                    json!({"inputs":inputs,"model_id":model}),
                )?
            }
            Task::Sound => post(
                key,
                "sound-generation",
                json!({"text":i.text,"duration_seconds":i.duration_ms as f64/1000.,"model_id":model}),
            )?,
            Task::Music => post(
                key,
                "music",
                json!({"prompt":i.text,"music_length_ms":i.duration_ms,"model_id":model}),
            )?,
            Task::Transcribe | Task::Align => upload(key, r, a.ok_or("Missing audio")?)?,
            _ => return Err("Unsupported ElevenLabs task or voice".into()),
        };
        if r.capability.input_audio() || i.timing {
            let v = decode(&body)?;
            out.captions = captions(&v);
            out.text = v["text"].as_str().unwrap_or(&i.text).into();
            if !r.capability.input_audio() {
                out.file = Some(("mp3", bytes(&v["audio_base64"])?));
            }
            if r.capability == Task::Transcribe && out.text.is_empty() && out.captions.is_empty() {
                return Err("No transcript returned. Check provider history.".into());
            }
        } else {
            out.file = Some(("mp3", body))
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timing_converts_provider_formats_to_real_caption_spans() {
        let ch = json!({"alignment":{"characters":["X","i","n"," ","c","h","à","o"],"character_start_times_seconds":[0.1,0.2,0.3,0.4,1.0,1.1,1.2,1.3],"character_end_times_seconds":[0.2,0.3,0.4,0.5,1.1,1.2,1.3,1.4]}});
        let cues = crate::local_tools::subtitles(&captions(&ch), 30).unwrap();
        assert_eq!(cues, vec![(3..15, "Xin".into()), (30..42, "chào".into())]);
        let words = json!({"words":[{"text":"hello","start":0.0,"end":0.4}]});
        assert!(captions(&words).contains("00:00:00,400"));
    }
}
