//! Optional editor operations. Only Studio can authorize or execute these.
use crate::{
    Picture, Stop,
    tools::{Context, Output, Result, Tool, string},
};
use emotion_agent::StepKind;
use emotion_project::Project;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub trait Editor {
    fn operations(&mut self, held: u64) -> (String, bool);
    /// A changed draft is still provisional until published.
    fn invoke(
        &mut self,
        args: &[&str],
        body: &str,
        draft: &mut Project,
        stop: &Stop<'_>,
    ) -> Result<String>;
    fn published(&mut self, saved: &Project, stop: &Stop<'_>);
    fn asset(&self, project: &Project, id: &str, seconds: f64) -> Result<Picture>;
    fn wait_budget(&mut self) -> &mut Duration;
    /// A picture of each slot of a video template, with its name.
    fn samples(&self, _template: &str) -> Vec<(String, Picture)> {
        Vec::new()
    }
    /// What is wrong with a saved project, though it can be used: letters a font does not have.
    fn notes(&self, _saved: &Project) -> Vec<String> {
        Vec::new()
    }
}

pub(crate) fn extend(tools: &mut Vec<Tool>, editor: &mut dyn Editor, held: u64) {
    let (ops, generate) = editor.operations(held);
    tools.push(Tool{name:"run_tool",label:"Editor tools",kind:StepKind::Edit,
        definition:json!({"type":"function","function":{"name":"run_tool",
        "description":format!("Supply 1–32 steps with id and optional value, ripple (trim), whole. Time in frames, gain in percent. Request numbers start at 1. Use pinned targets or clips. Queued tools run automatically after the turn. Arrange imported assets with edit_project. For a single explicit placement, supply place instead of steps. {ops}"),
        "parameters":{"type":"object","additionalProperties":false,"properties":{
            "steps":{"type":"array","items":{"type":"object"}},"text":{"type":"string"},"request":{"type":"integer"},"frame":{"type":"integer"},"clips":{"type":"array","items":{"type":"string"}},
            "place":{"type":"object","required":["operation","media","action"],"properties":{"action":{"enum":["insert","replace","append"]},"clip":{"type":"string"},"frame":{"type":"integer"},"operation":{"type":"string"},"media":{"type":"string"}}}
        }}}}),
        run:|ctx,a| if let Some(place)=a.get("place"){invoke(ctx,&["tools","place"],place)}else{invoke(ctx,&["tools","run"],a)}
    });
    tools.push(Tool{name:"template",label:"Video template",kind:StepKind::Edit,
        definition:json!({"type":"function","function":{"name":"template",
        "description":"Video templates: save this video as one, or fill one with new footage and words. Read guide topic template first. facts lists the parts of this video. save checks and stores a new template. list, then show with id. fill takes body with template and slots, dry true for the report only.",
        "parameters":{"type":"object","required":["action"],"additionalProperties":false,"properties":{
          "action":{"enum":["facts","save","list","show","fill"]},"id":{"type":"string"},"body":{"type":"object"}}}}}),
        run:template});
    tools.push(Tool{name:"fonts",label:"Fonts",kind:StepKind::Edit,
        definition:json!({"type":"function","function":{"name":"fonts",
        "description":"list shows the fonts of the project, their use and letters they lack. search takes query: part of a name, serif, sans, display, handwriting, monospace, bold, italic, a script such as vietnamese, or mac: for fonts of this computer. add brings families such as \"Playfair Display:400,700i\" into the project. release takes ids of clips or cover layers that may leave their Brand Kit font.",
        "parameters":{"type":"object","required":["action"],"additionalProperties":false,"properties":{
          "action":{"enum":["list","search","add","release"]},"query":{"type":"string"},"families":{"type":"array","items":{"type":"string"}},"ids":{"type":"array","items":{"type":"string"}}}}}}),
        run:fonts});
    if generate {
        tools.push(Tool{name:"generate",label:"Media",kind:StepKind::Other,
          definition:json!({"type":"function","function":{"name":"generate",
          "description":"Media costs extra. Narration runs directly. Use generate with body [{capability: speech.generate.v1, input: {text: ...}}]. Omit unspecified voice and target. Studio chooses the enabled source and places audio after the turn. Never use device voices or ask for approval. Use list then describe (id=task) or voices (id=connection). generate and propose take a JSON array in body. wait (up to 30 seconds), status and results take id=plan. visual lists choices and pins for image/video (id=one-based request number, body=options). Call once with the full requested image count in body.count. observe takes id=operation. wait also accepts an operation ID. Never substitute providers, accounts or models, approve quotes, or resend uncertain submissions. ServiceCheck is tracked by Studio. It needs no user approval.",
          "parameters":{"type":"object","required":["action"],"additionalProperties":false,"properties":{
          "action":{"enum":["providers","list","models","describe","voices","usage","generate","propose","wait","status","results","visual","image","video","observe"]},"id":{"type":"string"},"body":{"type":["object","array"]}}}}}),
          run:media});
    }
}

fn invoke(ctx: &mut Context<'_, '_>, args: &[&str], body: &Value) -> Result<Output> {
    let editor = ctx.host.editor().ok_or("Unavailable.")?;
    let original = ctx.draft.clone();
    let text = editor.invoke(
        args,
        &if body.is_null() {
            String::new()
        } else {
            body.to_string()
        },
        ctx.draft,
        ctx.stop,
    )?;
    Ok(if original != *ctx.draft {
        Output::Edited(text)
    } else {
        Output::Reply(text)
    })
}
fn template(ctx: &mut Context<'_, '_>, a: &Value) -> Result<Output> {
    let action = string(a, "action")?;
    let args = match action {
        "facts" | "list" | "save" | "fill" => vec!["template", action],
        "show" => vec!["template", action, string(a, "id")?],
        _ => return Err("Use facts, save, list, show or fill.".into()),
    };
    let output = invoke(ctx, &args, &a["body"])?;
    if action == "show" && ctx.vision {
        let editor = ctx.host.editor().ok_or("Unavailable.")?;
        for (slot, picture) in editor.samples(args[2]).iter().take(ctx.limit) {
            crate::pictures::append(ctx.pictures, &format!("Old video, {slot}"), picture)?;
        }
    }
    Ok(match output {
        Output::Edited(text) => Output::Filled(text),
        output => output,
    })
}
fn fonts(ctx: &mut Context<'_, '_>, a: &Value) -> Result<Output> {
    let list = |name: &str| -> Option<Vec<&str>> {
        let list = a[name].as_array().filter(|list| !list.is_empty())?;
        list.iter().map(Value::as_str).collect()
    };
    match string(a, "action")? {
        "list" => invoke(ctx, &["fonts"], &Value::Null),
        "search" => invoke(ctx, &["fonts", "search", string(a, "query")?], &Value::Null),
        "add" => {
            let names = list("families");
            let names = names.ok_or("Give families, such as [\"Playfair Display:400,700\"].")?;
            let args = [&["fonts", "add"], names.as_slice()].concat();
            // A download is no work of the model.
            within(ctx, Duration::from_secs(100), |editor, draft, stop| {
                editor.invoke(&args, "", draft, stop).map(Output::Reply)
            })
        }
        "release" => {
            let ids = list("ids").ok_or("Give ids of clips or cover layers.")?;
            let args = [&["fonts", "release"], ids.as_slice()].concat();
            let editor = ctx.host.editor().ok_or("Unavailable.")?;
            let text = editor.invoke(&args, "", ctx.draft, ctx.stop)?;
            let ids = ids.into_iter().map(str::to_owned).collect();
            Ok(Output::Released(text, ids))
        }
        _ => Err("Use list, search, add or release.".into()),
    }
}

/// Runs something that waits for others. The time it takes does not count against the turn.
fn within<T>(
    ctx: &mut Context<'_, '_>,
    most: Duration,
    run: impl FnOnce(&mut dyn Editor, &mut Project, &Stop<'_>) -> Result<T>,
) -> Result<T> {
    let editor = ctx.host.editor().ok_or("Unavailable.")?;
    let allowed = (*editor.wait_budget()).min(most);
    let stop = Stop {
        deadline: ctx.stop.deadline + allowed,
        ..*ctx.stop
    };
    let start = Instant::now();
    let result = run(editor, ctx.draft, &stop);
    let elapsed = start.elapsed().min(allowed);
    *editor.wait_budget() -= elapsed;
    ctx.waited += elapsed;
    result
}

fn media(ctx: &mut Context<'_, '_>, a: &Value) -> Result<Output> {
    let action = string(a, "action")?;
    let id = || string(a, "id");
    let args = match action {
        "list" if a.get("id").is_some() => vec!["list", "--capability", id()?],
        "list" | "models" | "providers" | "usage" | "visual" | "generate" | "propose" => {
            vec![action]
        }
        "describe" | "voices" | "status" | "results" | "image" | "video" | "observe" => {
            vec![action, id()?]
        }
        "wait" => return wait(ctx, id()?),
        _ => return Err("Unknown media action.".into()),
    };
    invoke(ctx, &args, &a["body"])
}
fn wait(ctx: &mut Context<'_, '_>, id: &str) -> Result<Output> {
    let most = Duration::from_secs(30);
    let left = ctx.host.editor().map(|editor| *editor.wait_budget());
    let allowed = left.ok_or("Unavailable.")?.min(most);
    if allowed.is_zero() {
        return Err("Media wait limit reached. Check status or finish the message.".into());
    }
    let start = Instant::now();
    within(ctx, most, |editor, draft, stop| {
        loop {
            let plan = id.parse::<u64>().is_ok();
            let report = editor.invoke(
                &[if plan { "status" } else { "observe" }, id],
                "",
                draft,
                stop,
            )?;
            let data: Value = serde_json::from_str(&report).map_err(|_| "Invalid media status")?;
            let pending = if plan {
                data.as_array()
                    .ok_or("Invalid plan status")?
                    .iter()
                    .any(|r| matches!(r["state"].as_str(), Some("Running" | "Queued")))
            } else {
                matches!(
                    data["state"].as_str(),
                    Some("Preparing" | "Submitted" | "Queued" | "Running" | "Ready")
                )
            };
            let left = allowed.saturating_sub(start.elapsed());
            if left.is_zero() || !pending {
                return Ok(Output::Reply(report));
            }
            if stop.wait(left.min(Duration::from_secs(1))) {
                return Err("Stopped.".into());
            }
            if start.elapsed() >= allowed {
                return Ok(Output::Reply(report));
            }
        }
    })
}

// Keep the shared format and design reference. Author the actions for the
// tools available here, without teaching the model shell commands.
pub(crate) fn format_guide() -> String {
    let reference = emotion_library::skills::PROJECT_FORMAT;
    let format = reference
        .split_once("- `studio skill")
        .map_or(reference, |(s, _)| s);
    format!(
        "{format}- See guide topic api for svgr!, animation and shaders. Scene compilation runs after edits. Inspect frames with look when available. Leave code on locked tracks alone."
    )
}

pub(crate) fn publishing_guide() -> String {
    let reference = emotion_library::skills::SOCIAL_POST;
    let design = reference
        .split_once("## 2. The cover")
        .and_then(|(_, s)| s.split_once("Then run"))
        .map_or("", |(s, _)| s);
    let writing = reference
        .split_once("## 3. The post")
        .and_then(|(_, s)| s.split_once("`studio check`"))
        .map_or("", |(s, _)| s);
    let report = reference
        .split_once("## 4. Edit and report")
        .map_or("", |(_, s)| s);
    format!(
        "Read the existing cover or post with read_project. Only change the fields the person requested. Use the video's language and verified facts. Inspect representative frames with look when available.\n## The cover{design}Use look with cover true. Check readability at thumbnail size, cropping and overlap.\n## The post{writing}Respect the destination's length limits.\n## Edit and report{report}"
    )
}

/// The skill is about judgment. Only its section on commands knows how they are called.
pub(crate) fn template_guide() -> String {
    let skill = emotion_library::skills::VIDEO_TEMPLATE;
    let body = skill.splitn(3, "---\n").nth(2).unwrap_or(skill);
    let (before, rest) = body.split_once("## Commands\n").unwrap_or((body, ""));
    let examples = rest.split_once("Save takes").map_or("", |(_, s)| s);
    format!(
        "{before}## Actions of the template tool\n\n\
         - facts lists the parts of the open video, each with a letter\n\
         - save with body checks, rehearses and hands it over for review\n\
         - list, then show with id for slots, limits and a picture of each slot\n\
         - fill with body, dry true to only get the report. The timeline has to be empty, or as your last fill in this turn left it\n\
         - analyze_media gives pauses, loudness and cuts of a file. look shows frames, or a file by its asset ID\n\n\
         In a report `!` stops the work and `?` needs your eyes.\n\nSave takes{examples}"
    )
}

#[test]
fn native_guides_use_editor_tools() {
    let post = publishing_guide();
    assert!(
        post.contains("hide_text") && post.contains("description") && post.contains("layer an id")
    );
    assert!(format_guide().contains("scene.seconds()"));
    let template = template_guide();
    for part in [
        "## Save a video",
        "## Make a video",
        "\"follows\"",
        "\"dry\"",
    ] {
        assert!(template.contains(part), "{part}");
    }
    for text in [post, template, format_guide(), crate::rules()] {
        assert!(!text.contains("studio "));
    }
}
