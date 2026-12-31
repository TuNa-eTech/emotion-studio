//! Opt-in checks against the isolated development Worker. Credentials stay in a
//! disposable HOME and use the same browser approval, device flow and app vault.
use super::{
    cloud::Session,
    wallet::{Access, Entry},
    *,
};
use emotion_ai_core::visual::Catalog;
use serde_json::Value;
use std::{cell::Cell, path::PathBuf, sync::Arc};

const ORIGIN: &str = "http://localhost:9487";

fn browser(server: &Server, email: &str, code: &str, site: &str) {
    let origin = &server.origin;
    let token = otp(server, email, site);
    let user_code =
        ureq::http::Uri::try_from(format!("{origin}/auth/device?user_code={code}")).unwrap();
    let (status, _) = read(
        "/auth/device",
        server
            .agent
            .get(user_code)
            .header("Authorization", format!("Bearer {}", token.as_str()))
            .call(),
    )
    .expect("confirm device");
    assert_eq!(status, 200);
    let (status, _) = read(
        "/auth/device/approve",
        server
            .agent
            .post(format!("{origin}/auth/device/approve"))
            .header("Origin", site)
            .header("Authorization", format!("Bearer {}", token.as_str()))
            .send_json(json!({"userCode":code})),
    )
    .expect("approve device");
    assert_eq!(status, 200);
    server.revoke(&token);
}

fn otp(server: &Server, email: &str, site: &str) -> Token {
    let origin = &server.origin;
    let send = |path: &str, data: Value| {
        let r = server
            .agent
            .post(format!("{origin}/auth/{path}"))
            .header("Origin", site);
        let (status, data) =
            read("development OTP", r.send_json(data)).expect("development browser request");
        assert_eq!(status, 200, "{path}");
        data
    };
    send(
        "email-otp/send-verification-otp",
        json!({"email":email,"type":"sign-in"}),
    );
    let data = send("sign-in/email-otp", json!({"email":email,"otp":"000000"}));
    #[derive(Deserialize)]
    struct Browser<'a> {
        token: &'a str,
    }
    let token = serde_json::from_slice::<Browser<'_>>(&data)
        .expect("development approval session")
        .token;
    Token::new(token.to_owned())
}

fn local() -> (Arc<Session>, String) {
    local_at(ORIGIN, "http://localhost:5021")
}

pub(super) fn local_at(origin: &str, site: &str) -> (Arc<Session>, String) {
    let home = PathBuf::from(
        std::env::var_os("EMOTION_STUDIO_JOINED_TEST").expect("disposable test home"),
    );
    assert!(
        home.is_absolute() && !home.is_symlink() && home.join("isolated-worker-test").is_file()
    );
    assert_eq!(std::env::home_dir().as_ref(), Some(&home));
    assert!(vault::app_dir().unwrap().starts_with(&home));
    assert_eq!(
        std::env::var_os("EMOTION_STUDIO_LIBRARY").unwrap(),
        home.join("projects")
    );
    assert_eq!(
        std::env::var_os("RUNE_PREFS_DIR").unwrap(),
        home.join("prefs")
    );
    assert!(std::env::var_os("EMOTION_STUDIO_AI_FIXTURE").is_none());
    let server = Server::chosen();
    assert_eq!(server.origin, origin);
    let who = std::env::var("EMOTION_STUDIO_TEST_USER").expect("disposable user");
    assert!(
        who.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    );
    let email = format!("{who}@localhost.test");
    if Saved::read(&server).is_none_or(|s| s.email != email) {
        let (_keep, rx) = mpsc::channel();
        let done = Cell::new(false);
        sign_in(&server, &rx, &|event| {
            match event {
                Event::Page { code, .. } => browser(&server, &email, &code, site),
                Event::SignedIn { email: actual } => done.set(actual == email),
                _ => panic!("device authorization failed"),
            }
            true
        });
        assert!(done.get());
        println!("Device approved and encrypted session saved");
    }
    (
        Session::connect(&email).expect("verified saved session"),
        who,
    )
}

#[test]
#[ignore = "requires isolated development API and CMS with simulated providers"]
fn device_and_wallet() {
    let (api, who) = local();
    let access: Access = api.get("ai/access").unwrap();
    let history: Vec<Entry> = api.get("credits/entries?limit=20").unwrap();
    let catalog: Catalog = api.get("ai/catalog").unwrap();
    let balance = history.iter().map(|e| e.amount).sum::<i64>();
    let legacy: Value = api.get("credits").unwrap();
    assert_eq!(legacy["balance"], access.available_credits);
    assert_eq!(balance, access.available_credits as i64);
    println!(
        "{who} plan={} enabled={} available={} held={} journal={} sum={} catalog={}",
        access.plan,
        access.enabled,
        access.available_credits,
        access.held_credits,
        history.len(),
        balance,
        catalog.items.len()
    );
    for q in &access.quotas {
        println!(
            "{} used={} held={} limit={}",
            q.kind, q.used, q.held, q.limit
        );
    }
    if access.plan == "free" {
        let quote = api.quote(
            &json!({"request":{"capability":"image.generate.v1","input":{"prompt":"Local test"}}}),
        );
        if access.manual_credits > 0 {
            assert!(access.can_generate());
            assert_eq!(access.manual_credits, access.available_credits);
            quote.expect("granted credits can fund a generation without Pro");
        } else {
            assert!(!access.can_generate());
            assert!(quote.unwrap_err().contains("Pro"));
            assert!(history.is_empty());
        }
    }
}

fn chat_imports(api: &Session) -> impl Iterator<Item = crate::ai::jobs::Record> {
    use crate::ai::jobs::{Phase, Record};
    std::fs::read_dir(wallet::storage(api).unwrap().join("jobs"))
        .unwrap()
        .flatten()
        .flat_map(|dir| std::fs::read_dir(dir.path()).unwrap().flatten())
        .filter_map(|f| serde_json::from_slice::<Record>(&std::fs::read(f.path()).ok()?).ok())
        .filter(|r| r.chat && r.phase == Phase::Imported)
}

#[test]
#[ignore = "isolated Worker after the two denied placements and one explicit insert followed by Undo"]
fn placement_after_reopen() {
    use crate::{local_tools::PlaceCall, request::Message};
    let (api, _) = local();
    let library =
        emotion_library::Library::open(std::env::var_os("EMOTION_STUDIO_LIBRARY").unwrap())
            .unwrap();
    let mut counts = [0; 3];
    for row in chat_imports(&api) {
        let job = api.lookup(&row.key, None).unwrap().unwrap();
        assert_eq!(row.job.as_ref(), Some(&job.id));
        assert_eq!(row.charged, job.charged_credits);
        assert_eq!(row.outputs.len(), 1);
        let doc = library.load(&row.project).unwrap();
        assert_eq!(doc.clips, emotion_project::Project::demo().clips);
        let media = &row.outputs[0].media;
        let allowed = |words: &str, frame: Option<u32>| {
            let mut msg = Message::from(words);
            msg.0[0].generation = Some(row.key.clone());
            let call: PlaceCall = serde_json::from_value(json!({"operation":row.key,"media":media,
                "action":"insert","frame":frame}))
            .unwrap();
            call.authorize(&msg.0[0], &row, &row.project, &doc).is_ok()
        };
        let explicit = "Generate a sign saying “Please insert here” and insert it at 12s";
        assert!(!allowed(explicit, Some(60)));
        if !row.placed.is_empty() {
            counts[2] += 1;
            assert!(!allowed(explicit, Some(360)));
        } else if row.op.video() {
            counts[1] += 1;
            assert!(!allowed(
                "Generate a video of a street and add audio at 2 seconds",
                Some(60)
            ));
            assert!(allowed(explicit, Some(360)));
        } else {
            counts[0] += 1;
            assert!(!allowed(
                "Generate an image of a slot with a sign saying ‘Please insert here’.",
                None
            ));
            assert!(allowed(explicit, Some(360)));
        }
    }
    assert_eq!(counts, [1, 1, 1]);
    println!(
        "Two scene denials and one consumed placement survived Undo and reload. Only frame 360 passed for unused results."
    );
}

#[test]
#[ignore = "isolated Worker after generating one local video and publishing changed terms"]
fn replay_after_reopen() {
    let (api, _) = local();
    let mut pending = chat_imports(&api).filter(|r| r.op.video());
    let row = pending.next().unwrap();
    assert!(pending.next().is_none());
    let quote = row.terms.unwrap();
    assert_eq!((quote.required_credits, quote.refund_percent), (320000, 75));
    let mut body = json!({"requestKey":row.key,"quoteId":quote.quote_id,
       "request":{"capability":"video.generate.v1","input":{"prompt":"Waves in the evening","durationMs":5000,"includeAudio":false}}});
    let previous = api.lookup(&row.key, None).unwrap().unwrap();
    assert_eq!(Some(&previous.id), row.job.as_ref());
    let cloud::Admission::Accepted(returned) = api.submit(&body).unwrap() else {
        panic!("replay lost its original job");
    };
    assert_eq!(returned.id, previous.id);
    assert_eq!(returned.charged_credits, Some(320000));
    body["request"]["input"]["prompt"] = "Another scene".into();
    assert!(matches!(api.submit(&body),Err((false,e)) if e.contains("different inputs")));
    let entries: Vec<Entry> = api.get("credits/entries?limit=20").unwrap();
    assert_eq!(entries.len(), 3);
    for (kind, amount) in [("hold", -320000), ("settle", 0)] {
        assert!(
            entries
                .iter()
                .any(|e| e.kind == kind && e.amount == amount && e.job_id == row.job)
        );
    }
    println!(
        "Replay returned one original job, one hold and one settlement. Changed content refused."
    );
}

#[test]
#[ignore = "isolated Worker with two disposable Pro accounts and local video assets"]
fn private_inputs_and_owner_only_download() {
    let (api, _) = local();
    let other_email = "desktop-exact@localhost.test";
    let server = Server::chosen();
    let token = otp(&server, other_email, "http://localhost:5021");
    let other = Session::verify(Server::chosen(), token.clone(), other_email).unwrap();
    assert!(other.scope != api.scope);
    let balance = api.get::<Access>("ai/access").unwrap().available_credits;
    let original: Vec<Entry> = api.get("credits/entries?limit=20").unwrap();
    let job = original.iter().find_map(|e| e.job_id.as_deref()).unwrap();
    let output = api
        .lookup("", Some(job))
        .unwrap()
        .unwrap()
        .outputs
        .remove(0);
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("owner.png");
    assert!(other.download(job, &output, &dest).is_err());
    assert!(!dest.exists());
    for url in [
        output.result_url.replace("emotion-studio", "other-app"),
        output.result_url.replace(ORIGIN, "https://outside.invalid"),
    ] {
        assert!(api.verify_result(job, 0, &url).is_err());
    }
    api.download(job, &output, &dest).unwrap();
    assert!(dest.is_file());
    crate::ai::inputs::tests::verify_rendered_inputs(|muted, mixed, last| {
        let upload = |p: &crate::ai::inputs::Prepared| {
            api.upload(&p.path, p.mime_type, p.size_bytes)
                .expect("private upload")
        };
        let video = upload(muted);
        let preview = upload(mixed);
        let image = upload(last);
        let edit = |id: &str, audio: bool| {
            json!({"request":{"capability":"video.edit.v1","input":{
            "prompt":"Muted clip","durationMs":5000,"includeAudio":audio,"assets":[{"role":"source","assetId":id}]}}})
        };
        let quote = api.quote(&edit(&video, false)).unwrap();
        assert_eq!(quote.required_credits, 320000);
        assert!(api.quote(&edit(&preview, true)).is_err());
        let change = json!({"request":{"capability":"image.edit.v1","input":{"prompt":"Edit this frame","assets":[{"role":"reference","assetId":image}]}}});
        assert_eq!(api.quote(&change).unwrap().required_credits, 20000);
        assert!(other.quote(&change).unwrap_err().contains("reference"));
        println!(
            "Owner-only output, private muted MP4, mixed Preview and frame uploads passed. The simulated catalog declines audio input."
        );
    });
    assert_eq!(
        api.get::<Access>("ai/access").unwrap().available_credits,
        balance
    );
    assert_eq!(
        api.get::<Vec<Entry>>("credits/entries?limit=20")
            .unwrap()
            .len(),
        original.len()
    );
    server.revoke(&token);
}

#[test]
#[ignore = "isolated Worker with a disposable account and test library"]
fn interrupt_before_post() {
    interrupt(false);
}

#[test]
#[ignore = "isolated Worker with an expendable private reference"]
fn interrupt_with_reference() {
    interrupt(true);
}

#[test]
#[ignore = "isolated Worker with a restricted pilot audience"]
fn outside_pilot() {
    let (api, _) = local();
    let access: Access = api.get("ai/access").unwrap();
    let history: Vec<Entry> = api.get("credits/entries?limit=20").unwrap();
    assert!(!access.enabled && access.held_credits == 0);
    assert!(api.get::<Catalog>("ai/catalog").unwrap().items.is_empty());
    assert!(
        api.quote(
            &json!({"request":{"capability":"image.generate.v1","input":{"prompt":"Local test"}}})
        )
        .is_err()
    );
    assert_eq!(
        api.get::<Vec<Entry>>("credits/entries?limit=20")
            .unwrap()
            .len(),
        history.len()
    );
    println!("Outside the selected audience. Empty catalog, quote denied and ledger unchanged.");
}

fn interrupt(reference: bool) {
    use crate::ai::jobs::{Context, Phase, Record};
    let (api, who) = local();
    let library =
        emotion_library::Library::open(std::env::var_os("EMOTION_STUDIO_LIBRARY").unwrap())
            .unwrap();
    let journal = api
        .get::<Vec<Entry>>("credits/entries?limit=20")
        .unwrap()
        .len();
    let doc = Arc::new(emotion_project::Project::demo());
    let project = library.create(&doc).unwrap();
    let owner = crate::projects::trust_key(&library, &project).unwrap();
    let files = Arc::new(library.files(&project));
    let root = wallet::storage(&api)
        .unwrap()
        .join("jobs")
        .join(emotion_ai_core::digest(owner.as_bytes()));
    let mut ctx = Context {
        api,
        library,
        doc,
        files,
        owner,
        root,
        project,
    };
    let mut inputs = Vec::new();
    let mut data = json!({"capability":"image.generate.v1","prompt":"Test after interruption"});
    if reference {
        let source = ctx.library.root().join("Sky.png");
        emotion_render::still(ctx.doc.clone(), &ctx.files, 0, 1., &source).unwrap();
        let asset = crate::importer::import(&ctx.library, &ctx.project, ctx.doc.fps, &source, None)
            .unwrap();
        let id = asset.id.clone();
        Arc::make_mut(&mut ctx.doc).assets.push(asset);
        ctx.library.save(&ctx.project, &ctx.doc).unwrap();
        inputs = crate::ai::inputs::available(
            &ctx.doc,
            &[crate::request::Attachment::Asset {
                id,
                name: "Sky".into(),
            }],
        );
        data = json!({"capability":"image.edit.v1","prompt":"Paint the sky","references":[{"reference":1,"role":"reference"}]});
    }
    let intent = serde_json::from_value(data).unwrap();
    let mut row = Record::new(&ctx, &intent, &inputs, false).unwrap();
    assert!(
        row.create(&ctx, &intent, &inputs, None, |r| {
            if r.phase == Phase::Submitted {
                ctx.api.cancel()
            }
        })
        .is_err()
    );
    ctx.api = Session::connect(&format!("{who}@localhost.test")).unwrap();
    let mut saved = ctx.records().unwrap().pop().unwrap();
    assert_eq!(saved.phase, Phase::Submitted);
    assert!(!saved.missing);
    assert!(saved.check(&ctx).is_err() && saved.missing);
    assert!(ctx.api.lookup(&saved.key, None).unwrap().is_none());
    assert_eq!(ctx.api.get::<Access>("ai/access").unwrap().held_credits, 0);
    assert_eq!(
        ctx.api
            .get::<Vec<Entry>>("credits/entries?limit=20")
            .unwrap()
            .len(),
        journal
    );
    println!("Stopped after durable intent and before POST. Authenticated lookup absent, no hold.");
}

#[test]
#[ignore = "requires isolated development API with the simulated Emotion model"]
fn emotion_message_ledger() {
    use crate::emotion::{Client, Renderer};
    use emotion_agent::{Event, Run};
    let (api, _) = local();
    let before: Access = api.get("ai/access").unwrap();
    let entry = api
        .agent_models()
        .unwrap()
        .models
        .into_iter()
        .find(|e| e.id == "emotion-1")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let lib = emotion_library::Library::open(dir.path()).unwrap();
    let id = lib
        .create(&emotion_project::Project::new("Example"))
        .unwrap();
    let req = emotion_harness::Request::new(
        lib.folder(&id),
        lib.load(&id).unwrap(),
        "Read this project.".into(),
    );
    let mut client = Client::new(api.clone(), entry, None);
    let (send, recv) = std::sync::mpsc::channel();
    let run = Run::native(
        || {},
        move |link| {
            let result = emotion_harness::run(link, &mut client, &mut Renderer::new(&req), req);
            send.send(client.bill).unwrap();
            result
        },
    );
    let turn = recv
        .recv_timeout(std::time::Duration::from_secs(90))
        .unwrap()
        .unwrap()
        .recv_timeout(std::time::Duration::from_secs(60))
        .unwrap();
    assert!(run.events().any(|e| matches!(e, Event::Started(_))));
    assert!(turn.calls >= 2);
    let after: Access = api.get("ai/access").unwrap();
    let entries: Vec<Entry> = api.get("credits/entries?limit=20").unwrap();
    assert_eq!(
        before.available_credits - after.available_credits,
        turn.charged_credits.unwrap()
    );
    assert_eq!(after.held_credits, before.held_credits);
    assert_eq!(
        after.available_credits as i64,
        entries.iter().map(|e| e.amount).sum::<i64>()
    );
}

#[cfg(unix)]
mod acceptance;
