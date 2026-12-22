use super::*;
use crate::services::failure;
const BASE: &str = "https://generativelanguage.googleapis.com/v1beta";
pub struct Gemini;
const VOICES: &str = "Zephyr Puck Charon Kore Fenrir Leda Orus Aoede Callirrhoe Autonoe Enceladus Iapetus Umbriel Algieba Despina Erinome Algenib Rasalgethi Laomedeia Achernar Alnilam Schedar Gacrux Pulcherrima Achird Zubenelgenubi Vindemiatrix Sadachbia Sadaltager Sulafat";

fn add_models(c: &mut Catalog, page: &Value) -> Answer<()> {
    for m in page["models"]
        .as_array()
        .ok_or("Invalid Gemini model list")?
    {
        let Some(id) = m["name"].as_str().and_then(|s| s.strip_prefix("models/")) else {
            continue;
        };
        if !id.starts_with("gemini-")
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
            || c.offers.iter().any(|o| o.model == id)
        {
            continue;
        }
        if let Some(methods) = m["supportedGenerationMethods"].as_array()
            && !methods.iter().any(|m| {
                matches!(
                    m.as_str(),
                    Some("generateContent" | "createInteraction" | "interactions")
                )
            })
        {
            continue;
        }
        if id.contains("-tts") {
            c.offers.push(Offer::new(Task::Speech, id, false, 1));
            c.offers.push(Offer::new(Task::Dialogue, id, false, 2));
        }
    }
    Ok(())
}

fn payload(r: &Request) -> Answer<Value> {
    let i = &r.input;
    let mut data = json!({"model":r.target.model,"store":false});
    match r.capability {
        Task::Speech | Task::Dialogue => {
            let mut speakers = Vec::<String>::new();
            let mut content = vec![];
            for line in &i.turns {
                let index = speakers
                    .iter()
                    .position(|v| v == &line.voice)
                    .unwrap_or_else(|| {
                        speakers.push(line.voice.clone());
                        speakers.len() - 1
                    });
                content.push(json!({"type":"text","text":line.text,"annotations":[{"type":"speech_metadata","speaker":format!("Speaker{}",index+1)}]}));
            }
            let speech = if r.capability == Task::Speech {
                content.push(json!({"type":"text","text":i.text}));
                json!([{"voice":i.voice}])
            } else {
                if speakers.len() != 2 {
                    return Err("Gemini dialogue needs exactly two different voices".into());
                }
                json!({"speakers": speakers.iter().enumerate().map(|(n,v)|json!({"speaker":format!("Speaker{}",n+1),"voice":v})).collect::<Vec<_>>()})
            };
            data["input"] = json!([{"type":"user_input","content":content}]);
            data["response_format"] = json!({"type":"audio"});
            data["generation_config"] = json!({"speech_config":speech});
        }
        _ => return Err("Unsupported Gemini capability".into()),
    }
    Ok(data)
}
fn parse(v: &Value) -> Answer<Output> {
    let mut o = Output {
        request_id: v["id"].as_str().unwrap_or_default().into(),
        ..Default::default()
    };
    for name in ["total_input_tokens", "total_output_tokens", "total_tokens"] {
        if let Some(n) = v["usage"][name].as_u64() {
            o.usage.insert(name.into(), n);
        }
    }
    let mut parts = v["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|step| step["type"] == "model_output")
        .flat_map(|step| step["content"].as_array().into_iter().flatten())
        .chain(v["outputs"].as_array().into_iter().flatten());
    let audio = parts
        .rfind(|part| part["type"] == "audio")
        .ok_or("No audio returned by Gemini. Check provider history.")?;
    let data = bytes(&audio["data"])?;
    if !data.starts_with(b"RIFF") {
        return Err("Expected Gemini WAV audio".into());
    }
    o.file = Some(("wav", data));
    Ok(o)
}
impl Adapter for Gemini {
    fn id(&self) -> &'static str {
        "gemini"
    }
    fn title(&self) -> &'static str {
        "Google Gemini"
    }
    fn discover(&self, key: &str) -> Answer<Catalog> {
        let mut c = Catalog::default();
        let mut token = String::new();
        let client = client();
        for _ in 0..25 {
            let mut req = client
                .get(format!("{BASE}/models"))
                .header("x-goog-api-key", key)
                .query("pageSize", "100");
            if !token.is_empty() {
                req = req.query("pageToken", &token)
            }
            let page = decode(&read(req.call().map_err(failure)?)?.1)?;
            add_models(&mut c, &page)?;
            token = page["nextPageToken"].as_str().unwrap_or_default().into();
            if token.is_empty() {
                break;
            }
        }
        if c.offers.is_empty() {
            return Err("No Gemini text-to-speech models available for this account.".into());
        }
        if c.offers.iter().any(|o| o.task == Task::Speech) {
            c.voices = VOICES
                .split_whitespace()
                .map(|s| (s.into(), s.into()))
                .collect();
        }
        Ok(c)
    }
    fn validate(&self, req: &Request) -> Answer<()> {
        req.validate()?;
        payload(req)?;
        Ok(())
    }
    fn generate(&self, key: &str, r: &Request, _: Option<Audio>) -> Answer<Output> {
        let body = payload(r)?;
        let response = client()
            .post(format!("{BASE}/interactions"))
            .header("x-goog-api-key", key)
            .header("Api-Revision", "2026-05-20")
            .send_json(body)
            .map_err(failure)?;
        parse(&decode(&read(response)?.1)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supports_only_compatible_model_families() {
        let mut c = Catalog::default();
        let page = json!({"models":[{"name":"models/gemini-flash-tts"},{"name":"models/gemini-flash-image"},{"name":"models/gemini-pro"},{"name":"models/gemini-live-flash"},{"name":"models/gemini-pro-stub","supportedGenerationMethods":["embedContent"]}]});
        add_models(&mut c, &page).unwrap();
        add_models(&mut c, &page).unwrap();
        assert_eq!(c.offers.len(), 2);
        assert!(
            c.offers.iter().all(|o| o.model == "gemini-flash-tts"
                && matches!(o.task, Task::Speech | Task::Dialogue))
        );
        assert!(
            c.offers
                .iter()
                .any(|o| o.task == Task::Dialogue && o.max_speakers == 2)
        )
    }
    #[test]
    fn dialogue_maps_repeated_speakers_without_speaking_metadata() {
        let mut req:Request=serde_json::from_value(json!({"capability":"dialogue.generate.v1","input":{"turns":[{"voice":"Puck","text":"Hello"},{"voice":"Kore","text":"Hi"},{"voice":"Puck","text":"Again"}]}})).unwrap();
        let body = payload(&req).unwrap();
        assert_eq!(
            body["input"][0]["content"][2]["annotations"][0]["speaker"],
            "Speaker1"
        );
        assert_eq!(
            body["generation_config"]["speech_config"]["speakers"][1]["voice"],
            "Kore"
        );
        assert_eq!(body["store"], false);
        req.input.turns[1].voice = "Puck".into();
        assert!(Gemini.validate(&req).is_err())
    }
    #[test]
    fn parse_only_generated_audio() {
        let response = json!({"id":"result","steps":[
            {"type":"user_input","content":[{"type":"audio","data":STANDARD.encode(b"RIFFinput")}]},
            {"type":"model_output","content":[{"type":"audio","data":STANDARD.encode(b"RIFFoutput")}]}
        ],"usage":{"total_tokens":50}});
        let out = parse(&response).unwrap();
        assert_eq!(out.usage["total_tokens"], 50);
        assert_eq!(out.file.unwrap(), ("wav", b"RIFFoutput".to_vec()));
        assert!(parse(&json!({"outputs":[{"type":"image","data":"test"}]})).is_err());
    }
}
