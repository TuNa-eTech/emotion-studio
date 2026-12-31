use super::*;
use serde_json::{Value, json};

const FIRST: &str = include_str!("../../../examples/brand_video/cases/1.json");

fn reply() -> Value {
    json!({
        "schema":"brand-video.v1","session":"P1","revision":1,"name":"Mây",
        "items":[{
            "key":"price","kind":"text","role":"Giá bán","measure":["fill","size"],
            "evidence":[
                {"sample":"A","box":[0.25,0.69,0.5,0.06]},
                {"sample":"C","box":[0.25,0.69,0.5,0.06]}
            ],
            "reason":"Hai giá khác nhau có cùng cách trình bày.","caution":""
        }],"question":null,"missing":[]
    })
}

#[test]
fn only_approved_samples_can_support_an_item() {
    let packet = Packet::parse(FIRST).unwrap();
    let mut r = reply();
    packet.review(&r.to_string()).unwrap();
    r["items"][0]["evidence"][1]["sample"] = json!("removed");
    assert!(packet.review(&r.to_string()).is_err());
}

#[test]
fn review_is_bound_to_the_packet_and_the_editable_subset() {
    let mut input: Value = serde_json::from_str(FIRST).unwrap();
    input["revision"] = json!(2);
    assert!(Packet::parse(&input.to_string()).is_err());
    input["name"] = json!("Mây");
    let p = Packet::parse(&input.to_string()).unwrap();
    let mut r = reply();
    assert!(p.review(&r.to_string()).is_err());
    r["revision"] = json!(2);
    r["name"] = json!("Other brand");
    assert!(p.review(&r.to_string()).is_err());
    r["name"] = json!("Mây");
    assert_eq!(p.review(&r.to_string()).unwrap().mode, Mode::Create);
    for (field, value) in [
        ("role", json!("Logo")),
        ("key", json!("hidden")),
        ("kind", json!("color")),
        ("measure", json!(["fill", "center"])),
        ("font", json!("synthetic")),
        ("remove", json!(true)),
        ("measure", json!(["fill", "fill"])),
    ] {
        let mut bad = r.clone();
        bad["items"][0][field] = value;
        assert!(p.review(&bad.to_string()).is_err(), "{field}");
    }
    input["targets"] = json!([]);
    assert!(
        Packet::parse(&input.to_string())
            .unwrap()
            .review(&r.to_string())
            .is_err()
    );
    input.as_object_mut().unwrap().remove("targets");
    assert!(Packet::parse(&input.to_string()).is_err());
    r["session"] = json!("expired");
    assert!(p.review(&r.to_string()).is_err());
}

#[test]
fn malformed_or_overbroad_packets_fail_closed() {
    let p: Value = serde_json::from_str(FIRST).unwrap();
    for (pointer, value) in [
        ("/rangeMs", json!([501, 3000])),
        ("/samples/0/id", json!("../A")),
        ("/samples/1/id", json!("C")),
        ("/samples/0/width", json!(0)),
        ("/samples/2/atMs", json!(3000)),
        ("/samples", json!([])),
        ("/schema", json!("brand-video.v2")),
        ("/revision", json!(0)),
        ("/targets", Value::Null),
        ("/targets/0/measure", json!(["width"])),
    ] {
        let mut bad = p.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert!(Packet::parse(&bad.to_string()).is_err(), "{pointer}");
    }
    let mut too_many = p.clone();
    too_many["samples"] = Value::Array(
        (0..13)
            .map(|n| {
                let mut s = p["samples"][0].clone();
                s["id"] = json!(n.to_string());
                s
            })
            .collect(),
    );
    assert!(Packet::parse(&too_many.to_string()).is_err());
}

#[test]
fn evidence_requires_unique_ids_and_valid_geometry() {
    let p = Packet::parse(FIRST).unwrap();
    let mut r = reply();
    for bounds in [
        json!([0, 0, 0, 1]),
        json!([-0.1, 0.1, 1, 0.2]),
        json!([0, 0, 0.5, -1]),
        json!([0.9, 0.2, 0.2, 0.1]),
        json!([0, 0.9, 0.1, 0.2]),
        json!([0, 0, 1]),
        json!(["0", 0, 1, 1]),
    ] {
        r["items"][0]["evidence"][0]["box"] = bounds;
        assert!(p.review(&r.to_string()).is_err());
    }
    r["items"][0]["evidence"][0]["box"] = json!([0, 0, 1, 1]);
    p.review(&r.to_string()).unwrap();
    r["items"][0]["evidence"][0]["sample"] = json!("C");
    assert!(p.review(&r.to_string()).is_err());
    r["items"][0]["evidence"] = json!([]);
    assert!(p.review(&r.to_string()).is_err());
}

#[test]
fn untrusted_output_cannot_add_assets_or_persist_an_action() {
    let p = Packet::parse(FIRST).unwrap();
    let mut r = reply();
    for s in [
        "",
        "file:///tmp/logo.png",
        "https://example.org",
        "data:image/png;base64,AA==",
        "Open /tmp/logo",
        "[open](javascript:alert(1))",
        "logo=data:image/png;base64,AAAA",
        "asset=/tmp/logo.png",
        "../logo",
        "<edit>",
        "a\nb",
        "#FF0055",
        &"f".repeat(64),
        &"á".repeat(257),
    ] {
        r["items"][0]["reason"] = json!(s);
        assert!(p.review(&r.to_string()).is_err(), "{s}");
    }
    let mut r = reply();
    for field in [
        "logo", "font", "url", "editor", "publish", "term", "asset", "color", "selected",
    ] {
        r["items"][0][field] = json!("unapproved");
        assert!(p.review(&r.to_string()).is_err(), "{field}");
        r["items"][0].as_object_mut().unwrap().remove(field);
    }
    r["items"][0]["evidence"][0]["file"] = json!("unapproved");
    assert!(p.review(&r.to_string()).is_err());
    let valid = reply().to_string();
    for s in [
        format!(" {valid} {valid}"),
        format!("Output {valid}"),
        format!("{valid}{}", " ".repeat(65536)),
        valid.replacen('{', r#"{"name":"Other","#, 1),
    ] {
        assert!(p.review(&s).is_err());
    }
}

#[test]
fn two_identities_require_distinct_links_and_matching_measurements() {
    let p = Packet::parse(include_str!("../../../examples/brand_video/cases/2.json")).unwrap();
    let mut r = reply();
    r["session"] = json!("P2");
    r["items"] = Value::Array(
        ["left", "right"]
            .into_iter()
            .map(|key| {
                json!({
                    "key":key,"kind":"mark","role":key,"measure":["center","width"],
                    "reason":"Corner mark","caution":"Uncertain ownership",
                    "evidence":[{"sample":"M","box":[if key=="left"{0.05}else{0.71},0.07,0.2,0.15]}]
                })
            })
            .collect(),
    );
    r["question"] = json!({"text":"Which is yours?","options":["left","right"]});
    let review = p.review(&r.to_string()).unwrap();
    assert_eq!(review.question.unwrap().options.len(), 2);
    for bad in [
        json!(["left", "left"]),
        json!(["left", "other"]),
        json!(["left"]),
    ] {
        let mut invalid = r.clone();
        invalid["question"]["options"] = bad;
        assert!(p.review(&invalid.to_string()).is_err());
    }
    r["items"][0]["measure"] = json!(["size"]);
    assert!(p.review(&r.to_string()).is_err());
    r["items"][0]["measure"] = json!(["fill"]);
    r["items"][0]["kind"] = json!("color");
    p.review(&r.to_string()).unwrap();
    r["items"][0]["kind"] = json!("note");
    assert!(p.review(&r.to_string()).is_err());
    r["items"][0]["measure"] = json!([]);
    p.review(&r.to_string()).unwrap();
    r["question"] = Value::Null;
    r["items"][0]["key"] = json!("right");
    assert!(p.review(&r.to_string()).is_err());
    r["items"] = Value::Array(
        (0..33)
            .map(|n| {
                let mut item = r["items"][0].clone();
                item["key"] = json!(n.to_string());
                item
            })
            .collect(),
    );
    assert!(p.review(&r.to_string()).is_err());
}

#[test]
fn inspection_may_abstain_with_an_explanation() {
    let p = Packet::parse(include_str!("../../../examples/brand_video/cases/3.json")).unwrap();
    let mut r = reply();
    r["session"] = json!("P3");
    r["items"] = json!([]);
    assert!(p.review(&r.to_string()).is_err());
    r["missing"] = json!(["Chưa thấy lớp chữ nào. Hãy chọn đoạn có phụ đề."]);
    assert_eq!(p.review(&r.to_string()).unwrap().mode, Mode::Inspect);
}

#[test]
fn wire_objects_cannot_be_substituted_with_positional_arrays_or_tagged_enums() {
    let p = Packet::parse(FIRST).unwrap();
    let mut r = reply();
    r["items"][0]["evidence"][0] = json!(["A", [0.25, 0.69, 0.5, 0.06]]);
    assert!(p.review(&r.to_string()).is_err());
    let mut r = reply();
    r["items"][0]["kind"] = json!({"text":null});
    assert!(p.review(&r.to_string()).is_err());
    let mut r = reply();
    r["items"][0]["measure"] = json!([{"size":null}]);
    assert!(p.review(&r.to_string()).is_err());
    let mut input: Value = serde_json::from_str(FIRST).unwrap();
    input["targets"][0] = json!(["price", "text", "Giá bán", ["fill", "size"]]);
    assert!(Packet::parse(&input.to_string()).is_err());
}
