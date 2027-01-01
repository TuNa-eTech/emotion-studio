use crate::{Host, Shot, Stop, edit, pictures, scene};
use emotion_agent::{About, Question, Reply, StepKind};
use emotion_library::skills;
use emotion_project::{Content, Project};
use serde_json::{Value, json};
use std::{
    fmt::Write,
    time::{Duration, Instant},
};

pub type Result<T, E = String> = std::result::Result<T, E>;
pub fn string<'a>(a: &'a Value, k: &str) -> Result<&'a str> {
    a[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Give {k} as a nonempty string."))
}

pub fn ids(a: &Value) -> Result<Vec<&str>> {
    let v = a.get("ids").unwrap_or(&a["id"]);
    if let Some(id) = v.as_str() {
        return Ok(vec![id]);
    }
    v.as_array()
        .filter(|a| !a.is_empty())
        .ok_or("Give id or ids.")?
        .iter()
        .map(|id| id.as_str().ok_or("IDs must be strings.".into()))
        .collect()
}

pub fn bound(mut s: String, max: usize) -> String {
    if s.len() > max {
        let end = "… More omitted. Narrow the range or read_project by IDs, track or offset.";
        s.truncate(s.floor_char_boundary(max.saturating_sub(end.len())));
        s.push_str(&end[..end.floor_char_boundary(max.min(end.len()))]);
    }
    s
}

pub fn time(f: u32, fps: u32) -> String {
    let tenths = (u64::from(f) * 10 + u64::from(fps) / 2) / u64::from(fps);
    format!(
        "{f}f {}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
}

pub fn read(project: &Project, args: &Value) -> Result<String> {
    let part = args["part"].as_str().unwrap_or("outline");
    let offset = args["offset"].as_u64().unwrap_or_default() as usize;
    match part {
        "assets" => {
            return Ok(json!(project.assets.iter().skip(offset).collect::<Vec<_>>()).to_string());
        }
        "cover" => return Ok(json!(project.cover).to_string()),
        "post" => return Ok(json!(project.post).to_string()),
        "groups" => return Ok(json!(project.groups).to_string()),
        "outline" => {}
        _ => return Err("Use outline, assets, cover, post or groups.".into()),
    }
    let selected = if args.get("ids").or(args.get("id")).is_some() {
        ids(args)?
    } else {
        vec![]
    };
    let detail = !selected.is_empty()
        || ["from", "to", "track", "offset"]
            .iter()
            .any(|k| args.get(k).is_some());
    let mut outline = String::new();
    if !detail {
        writeln!(
            outline,
            "{} {} {:?} {} fps, {} background {}. Tracks bottom to top: {}",
            project.title,
            json!(project.size),
            project.size.pixels(),
            project.fps,
            time(project.duration, project.fps),
            project.background,
            json!(project.tracks)
        )
        .expect("writing to a String cannot fail");
        writeln!(
            outline,
            "Scenes: {}. Cover: {}. Post: {}. Groups: {}. {} clips.",
            json!(project.scenes.keys().collect::<Vec<_>>()),
            bound(json!(project.cover).to_string(), 500),
            bound(json!(project.post).to_string(), 500),
            json!(project.groups),
            project.clips.len()
        )
        .expect("writing to a String cannot fail");
    }
    for clip in project
        .clips
        .iter()
        .filter(|clip| {
            (selected.is_empty() || selected.contains(&clip.id.as_str()))
                && args.get("track").is_none_or(|t| *t == clip.track)
                && args["from"]
                    .as_u64()
                    .is_none_or(|f| u64::from(clip.end()) > f)
                && args["to"]
                    .as_u64()
                    .is_none_or(|f| u64::from(clip.start) < f)
        })
        .skip(offset)
    {
        write!(
            outline,
            "{}–{} ",
            time(clip.start, project.fps),
            time(clip.end(), project.fps)
        )
        .expect("writing to a String cannot fail");
        if detail || project.clips.len() <= 30 {
            writeln!(outline, "{}", json!(clip)).expect("writing to a String cannot fail")
        } else {
            let content = json!(clip.content);
            let (kind, body) = content
                .as_object()
                .and_then(|object| object.iter().next())
                .expect("each clip has exactly one content kind");
            let id = ["text", "asset", "scene"]
                .iter()
                .find_map(|k| body[k].as_str())
                .unwrap_or("");
            writeln!(
                outline,
                "{} {} {} {kind} {} @{},{}",
                clip.id,
                clip.track,
                clip.label,
                bound(id.into(), 160),
                body["x"],
                body["y"]
            )
            .expect("writing to a String cannot fail")
        }
    }
    if !detail {
        for asset in &project.assets {
            writeln!(
                outline,
                "Asset {} {} {} {}",
                asset.id,
                asset.name,
                json!(asset.media),
                asset
                    .media
                    .frames()
                    .map_or(String::new(), |n| time(n, project.fps))
            )
            .expect("writing to a String cannot fail")
        }
    }
    if outline.is_empty() {
        return Err("No clips matched. Check IDs and times in the outline.".into());
    }
    Ok(outline)
}

pub struct Context<'a, 'b> {
    pub draft: &'a mut Project,
    pub good: &'a Project,
    pub host: &'a mut dyn Host,
    pub stop: &'a Stop<'b>,
    pub pictures: &'a mut Vec<Value>,
    pub waited: Duration,
    pub limit: usize,
    /// The model can see pictures.
    pub vision: bool,
}

fn ask(context: &mut Context<'_, '_>, args: &Value) -> Result<String> {
    let questions = args["questions"]
        .as_array()
        .filter(|question| (1..=4).contains(&question.len()))
        .ok_or("Supply one to four questions.")?;
    let mut list = vec![];
    for question in questions {
        let mut options = vec![];
        for option in question["options"]
            .as_array()
            .filter(|o| !o.is_empty())
            .ok_or("Give options for each question.")?
        {
            options.push(if let Some(s) = option.as_str() {
                (s.into(), String::new())
            } else {
                (
                    string(option, "label")?.into(),
                    option["description"].as_str().unwrap_or_default().into(),
                )
            });
        }
        list.push(Question {
            question: string(question, "question")?.into(),
            options,
            several: question["several"] == true,
        });
    }
    let start = Instant::now();
    let reply = context.stop.link.ask(About::Questions(list));
    context.waited += start.elapsed();
    match reply {
        Some(Reply::Answers(answers)) => Ok(answers.join("\n")),
        None => Err("Stopped.".into()),
        _ => Err("No answers given.".into()),
    }
}

fn look(context: &mut Context<'_, '_>, args: &Value) -> Result<String> {
    if let Some(asset) = args.get("asset") {
        let id = asset.as_str().ok_or("Give an asset ID.")?;
        let seconds = args
            .get("time")
            .map_or(Some(0.), Value::as_f64)
            .filter(|v| *v >= 0.)
            .ok_or("Give time in seconds.")?;
        let image = context
            .host
            .editor()
            .ok_or("Asset preview unavailable.")?
            .asset(context.draft, id, seconds)?;
        pictures::append(
            context.pictures,
            &format!("Asset {id} at {seconds}s"),
            &image,
        )?;
        return Ok("Source picture follows.".into());
    }
    let valid = context.draft == context.good;
    let project = context.good;
    let source = if valid {
        "current draft"
    } else {
        "last good version, pending edits excluded"
    };
    if project.duration == 0 {
        return Err("There are no frames to show. Add a clip first.".into());
    }
    let shots = if args["cover"] == true {
        vec![Shot::Cover]
    } else {
        let clip = args["clip"].as_str();
        let frames = if let Some(v) = args["frames"].as_array() {
            v.clone()
        } else {
            vec![args["frame"].clone()]
        };
        if frames.is_empty() || frames.len() > context.limit {
            return Err(format!("Give 1–{} frames.", context.limit));
        }
        frames
            .iter()
            .map(|v| {
                let frame = v
                    .as_u64()
                    .filter(|&f| f < u64::from(project.duration))
                    .ok_or("Frame outside the video.")? as u32;
                if let Some(id) = clip
                    && !project
                        .clips
                        .iter()
                        .any(|x| x.id == id && x.contains(frame))
                {
                    return Err("Pick a frame within this clip.");
                }
                Ok(Shot::Frame {
                    frame,
                    clip: clip.map(str::to_owned),
                })
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    if shots.len() > context.limit {
        return Err(format!("Ask for at most {} pictures.", context.limit));
    }
    let mut parts = vec![];
    for shot in shots {
        if context.stop.stopped() {
            return Err("Stopped.".into());
        }
        let picture = context.host.still(project, &shot, context.stop)?;
        let label = match shot {
            Shot::Cover => format!(
                "Cover {}",
                time(
                    project
                        .cover
                        .as_ref()
                        .map_or(0, |x| x.frame.min(project.duration.saturating_sub(1))),
                    project.fps
                )
            ),
            Shot::Frame { frame, .. } => time(frame, project.fps),
        };
        pictures::append(&mut parts, &format!("{label}, {source}"), &picture)?;
    }
    context.pictures.extend(parts);
    Ok(format!("Pictures follow from the {source}."))
}

fn guide(a: &Value) -> Result<String> {
    let topic = string(a, "topic")?;
    let body = match topic {
        "format" => return Ok(scene::lines(&crate::editor::format_guide(), a)),
        "scenes" => skills::FFRAMES_VIDEO,
        "template" => return Ok(scene::lines(&crate::editor::template_guide(), a)),
        "post" | "cover" => return Ok(scene::lines(&crate::editor::publishing_guide(), a)),
        _ => {
            skills::FFRAMES_REFERENCES
                .iter()
                .find(|(name, _)| *name == topic)
                .ok_or("Choose a listed guide topic.")?
                .1
        }
    };
    Ok(scene::lines(body, a))
}

/// Each invocation reports its effect. The kind shown in Chat only controls presentation.
#[derive(Debug)]
pub enum Output {
    Reply(String),
    Edited(String),
    /// A video template was put on the timeline, with fonts and locked tracks of its own.
    Filled(String),
    /// These texts may leave the fonts of the brand kit.
    Released(String, Vec<String>),
}

pub struct Tool {
    pub name: &'static str,
    pub label: &'static str,
    pub kind: StepKind,
    pub definition: Value,
    pub run: fn(&mut Context<'_, '_>, &Value) -> Result<Output>,
}

pub fn catalog(vision: bool) -> Vec<Tool> {
    use StepKind::*;
    let mut tools = vec![];
    let string = json!({"type":"string"});
    let number = json!({"type":"integer"});
    let ids = json!({"type":"array","items":string});
    macro_rules! tool {
        ($name:literal,$label:literal,$kind:expr,$desc:literal,$fields:tt,$required:tt,$run:expr) => {
            tools.push(Tool {
                name: $name,
                label: $label,
                kind: $kind,
                definition: json!({
                    "type":"function",
                    "function":{
                        "name":$name, "description":$desc,
                        "parameters":{
                            "type":"object", "properties":$fields,
                            "required":$required, "additionalProperties":false
                        }
                    }
                }),
                run:$run
            })
        }
    }
    tool!(
        "read_project","timeline",Read,
        "Outline or full clips filtered by ids, track or [from,to) frames. Offset skips clips or assets.",
        {"part":{"enum":["outline","assets","cover","post","groups"]},"ids":ids,"track":string,"from":number,"to":number,"offset":number},
        [], |context, args| read(context.draft, args).map(Output::Reply)
    );
    tool!(
        "edit_project","timeline",Edit,
        "One atomic list. set merges fields into ids, copy takes one id, remove needs with_clips for occupied tracks. add kind clip/track/layer with fields and optional zero-based position. shift ids or from (optionally track) by signed frames. project, cover and post merge fields.",
        {"edits":{"type":"array","items":{"type":"object","required":["op"],
            "properties":{
                "op":{"enum":["set","add","copy","remove","shift","project","cover","post"]},
                "id":string,"ids":ids,"kind":{"enum":["clip","track","layer"]},
                "fields":{"type":["object","null"]},"position":number,"new_id":string,
                "with_clips":{"type":"boolean"},"track":string,"from":number,"by":number}}}},
        ["edits"], |context, args| edit::edit(context.draft, args)
    );
    tool!(
        "read_scene","scenes",Read,
        "List scenes with uses or read one by name. Lines from and to are inclusive, starting at 1.",
        {"name":string,"from":number,"to":number},
        [], |context, args| scene::read(context.draft, args).map(Output::Reply)
    );
    tool!(
        "edit_scene","scene",Edit,
        "Create with source, replace old with new (one occurrence unless all), or delete. Use module name without extension.",
        {"name":string,"op":{"enum":["create","replace","delete"]},"source":string,"old":string,"new":string,"all":{"type":"boolean"}},
        ["name","op"], |context, args| scene::edit(context.draft, args)
    );
    tool!(
        "guide","editing guide",Read,
        "Topics: format, scenes, api (drawing), design, captions, audio, 3d, post, cover, template (video templates). Optional inclusive line range.",
        {"topic":string,"from":number,"to":number},
        ["topic"], |_, args| guide(args).map(Output::Reply)
    );
    tool!(
        "ask_user","Ask about the edit",Other,
        "Show one to four clickable questions for decisions that affect the result.",
        {"questions":{"type":"array","minItems":1,"maxItems":4,"items":{"type":"object",
            "properties":{
                "question":string,"options":ids,"several":{"type":"boolean"}},"required":["question","options"]}}},
        ["questions"], |context, args| ask(context, args).map(Output::Reply)
    );
    tool!(
        "analyze_media","Analyze source",Read,
        "Asset or clip ID. File seconds, plus clip frames. Pause defaults: 0.4s, -30 dB relative to peak.",
        {"id":string,"what":{"type":"array","items":{"enum":["pauses","loudness","cuts"]},"minItems":1},"from":{"type":"number"},"to":{"type":"number"},"min_pause":{"type":"number"},"threshold_db":{"type":"number"}},
        ["id","what"], |c,a| c.host.analyze(c.draft,a,c.stop).map(Output::Reply)
    );
    if vision {
        tool!(
            "look","View the result",Other,
            "View 1–12 frames, optionally around a clip ID, or use cover true. Earlier edits in the same answer are checked first. Or inspect an asset by ID with time in seconds before placement.",
            {"asset":string,"time":{"type":"number"},"frames":{"type":"array","items":number},"clip":string,"cover":{"type":"boolean"}},
            [], |context, args| look(context, args).map(Output::Reply)
        );
    }
    #[cfg(not(windows))]
    tool!(
        "script","Work with the timeline",Other,
        "Run a synchronous JavaScript function body over project (draft in guide format, no scene source). Return data or {edits:[...]} as in edit_project. Only returned edits apply. Bounded console.log, 500 ms, 64 MiB, no imports or I/O. Example: return {edits:project.clips.filter(c=>c.content.Text).filter((_,i)=>i%2).map(c=>({op:'set',id:c.id,fields:{size:c.content.Text.size*1.1}}))}",
        {"code":string}, ["code"], crate::script::run
    );
    tools
}

pub fn label(project: &Project, tool: &Tool, args: &Value) -> String {
    let target = &args["edits"][0];
    let id = target["id"]
        .as_str()
        .or_else(|| target["ids"][0].as_str())
        .or_else(|| args["ids"][0].as_str());
    if let Some(clip) = project.clips.iter().find(|c| Some(c.id.as_str()) == id) {
        return clip.label.clone();
    }
    if let Some(name) = args["name"].as_str()
        && let Some(clip) = project
            .clips
            .iter()
            .find(|c| matches!(&c.content,Content::Scene{scene,..} if scene==name))
    {
        return clip.label.clone();
    }
    tool.label.into()
}
