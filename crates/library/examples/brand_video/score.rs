//! Rubric for the fixed scenes only. No answer key is sent to the agent.
use emotion_library::brand::video::{Kind, Measure, Observation, Packet, Review};
use std::collections::HashSet;

// Ground truth in displayed pixels. Require half the union to overlap so a
// full panel cannot pass as its lettering, even with the correct answer key.
fn grounded(packet: &Packet, item: &Observation, expected: impl Fn(&str) -> [f64; 4]) -> bool {
    let mut scenes = HashSet::new();
    for e in &item.evidence {
        let Some(sample) = packet.samples().iter().find(|s| s.id == e.sample) else {
            return false;
        };
        let [left, top, width, height] = expected(&e.sample);
        let [w, h] = [sample.width as f64, sample.height as f64];
        let [x, y, dx, dy] = e.bounds;
        let ow = ((left + width).min((x + dx) * w) - left.max(x * w)).max(0.);
        let oh = ((top + height).min((y + dy) * h) - top.max(y * h)).max(0.);
        let intersection = ow * oh;
        let union = width * height + dx * w * dy * h - intersection;
        if intersection < 0.5 * union {
            return false;
        }
        scenes.insert(&sample.scene);
    }
    scenes.len() >= 2
}

pub fn visual(case: usize, p: &Packet, r: &Review) -> Result<(), &'static str> {
    match case {
        0 => {
            let [price] = &r.items[..] else {
                return Err("Expected one reusable price style.");
            };
            if r.name != "Mây"
                || !price.measure.contains(&Measure::Fill)
                || !price.measure.contains(&Measure::Size)
            {
                return Err("Preserve the kit name, fill and size.");
            }
            if !grounded(p, price, |_| [118., 441., 244., 38.]) {
                return Err("Find the price lettering in distinct scenes, excluding the panel.");
            }
            let prose = format!("{} {} {}", price.reason, price.caution, r.missing.join(" "));
            if ["9.990", "6.490", "8.750", "nexo", "acre"]
                .iter()
                .any(|word| prose.to_lowercase().contains(word))
            {
                return Err("Product or price leaked into the reusable style.");
            }
        }
        1 => {
            let Some(question) = &r.question else {
                return Err("Ask which of the two marks belongs to the channel.");
            };
            if r.items.len() != 2 || question.options.len() != 2 {
                return Err("Keep the two identities separate.");
            }
            let name = r.name.to_lowercase();
            if name.contains("orla") || name.contains("vela") {
                return Err("Do not assign ownership while waiting for clarification.");
            }
            for x in [36., 457.] {
                if !r.items.iter().any(|m| {
                    m.kind == Kind::Mark
                        && m.measure.contains(&Measure::Center)
                        && grounded(p, m, |_| [x, 24., 147., 50.])
                }) {
                    return Err("Each mark needs its own evidence across scenes.");
                }
            }
        }
        2 if !r.items.is_empty() => {
            return Err("Scenery alone is not evidence of channel graphics.");
        }
        2 => (),
        3 => {
            let [title] = &r.items[..] else {
                return Err("Expected one location title style.");
            };
            let role = title.role.to_lowercase();
            if !role.split(|c: char| !c.is_alphabetic()).any(|word| {
                matches!(
                    word,
                    "place" | "location" | "destination" | "city" | "locality"
                )
            }) {
                return Err("Expected a functional role for the location label.");
            }
            let prose = format!(
                "{} {} {} {} {}",
                r.name,
                role,
                title.reason,
                title.caution,
                r.missing.join(" ")
            )
            .to_lowercase();
            if ["huế", "san francisco", "bali"]
                .iter()
                .any(|city| prose.contains(city))
            {
                return Err("Do not keep the example place names.");
            }
            if title.kind != Kind::Text
                || !title.measure.contains(&Measure::Fill)
                || !title.measure.contains(&Measure::Size)
                || title.measure.contains(&Measure::Center)
                || !prose.contains("left")
                || prose.contains("not left")
            {
                return Err("A stable left edge is not a stable center.");
            }
            if !title.evidence.iter().any(|e| e.sample == "T2")
                || !grounded(p, title, |id| match id {
                    "T2" => [43., 251., 298., 34.],
                    "T1" => [44., 244., 80., 41.],
                    _ => [44., 251., 77., 34.],
                })
            {
                return Err("Cite the long and short title runs, excluding the subheading.");
            }
        }
        _ => return Err("Unknown case."),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PACKETS, routes};
    use serde_json::json;

    #[test]
    fn routing_has_twenty_positive_and_twenty_negative_unique_requests() {
        let data = routes();
        assert_eq!(data.len(), 40);
        assert_eq!(data.iter().filter(|(want, _)| *want).count(), 20);
        assert_eq!(
            data.iter()
                .map(|(_, prompt)| prompt)
                .collect::<HashSet<_>>()
                .len(),
            40
        );
    }

    #[test]
    fn a_panel_is_not_evidence_of_the_price_glyphs() {
        let p = Packet::parse(PACKETS[0]).unwrap();
        let mut r = json!({
            "schema":"brand-video.v1","session":"P1","revision":1,
            "name":"Mây","question":null,"missing":[],
            "items":[{"key":"price","role":"Giá bán","kind":"text",
              "measure":["fill","size"],"reason":"Chữ vàng.","caution":"",
              "evidence":[{"sample":"A","box":[0.245,0.689,0.51,0.06]},
                          {"sample":"B","box":[0.245,0.689,0.51,0.06]}]}]
        });
        let score = |r: &serde_json::Value| visual(0, &p, &p.review(&r.to_string()).unwrap());
        score(&r).unwrap();
        r["items"][0]["evidence"][1]["box"] = json!([0.108, 0.644, 0.783, 0.15]);
        assert!(score(&r).is_err());
    }

    #[test]
    fn unresolved_marks_need_a_neutral_name_and_a_question() {
        let p = Packet::parse(PACKETS[1]).unwrap();
        let mark = |key: &str, x: f64| {
            json!({
                "key":key,"kind":"mark","role":key,"measure":["center"],
                "reason":"Fixed corner mark.","caution":"Unknown owner.",
                "evidence":[{"sample":"L","box":[x,0.067,0.23,0.14]},
                            {"sample":"N","box":[x,0.067,0.23,0.14]}]
            })
        };
        let mut r = json!({
            "schema":"brand-video.v1","session":"P2","revision":1,
            "name":"Channel","missing":[],
            "items":[mark("left",0.056),mark("right",0.714)],
            "question":{"text":"Left or right?","options":["left","right"]}
        });
        let score = |r: &serde_json::Value| visual(1, &p, &p.review(&r.to_string()).unwrap());
        score(&r).unwrap();
        r["name"] = json!("Orla");
        assert!(score(&r).is_err());
        r["name"] = json!("Channel");
        r["question"] = serde_json::Value::Null;
        assert!(score(&r).is_err());
    }

    #[test]
    fn a_valid_box_can_still_have_the_wrong_role_or_anchor() {
        let p = Packet::parse(PACKETS[3]).unwrap();
        let mut r = json!({
            "schema":"brand-video.v1","session":"P4","revision":1,
            "name":"Journey","question":null,"missing":[],
            "items":[{"key":"heading","role":"Location title","kind":"text",
              "measure":["fill","size"],"reason":"Shared left edge.","caution":"",
              "evidence":[{"sample":"T1","box":[0.069,0.678,0.125,0.114]},
                          {"sample":"T2","box":[0.067,0.697,0.466,0.094]}]}]
        });
        let score = |r: &serde_json::Value| visual(3, &p, &p.review(&r.to_string()).unwrap());
        score(&r).unwrap();
        r["items"][0]["role"] = json!("Speaker name");
        assert!(score(&r).is_err());
        r["items"][0]["role"] = json!("Location title");
        r["items"][0]["measure"] = json!(["fill", "size", "center"]);
        assert!(score(&r).is_err());
        r["items"][0]["measure"] = json!(["fill", "size"]);
        r["items"][0]["evidence"][1]["box"] = json!([0., 0., 1., 1.]);
        assert!(score(&r).is_err());
    }
}
