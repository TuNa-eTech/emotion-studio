//! Inspect a local file without writing images or contacting a provider.
//! The example uses ffprobe for duration. The app already has its own probe.
use super::Result;
use emotion_library::brand::video::local::{Session, Source, Typeface};
use serde_json::json;
use std::{ffi::OsString, ops::Range, path::Path, process::Command, sync::atomic::AtomicBool};

fn inspect(file: &Path, range: Option<Range<u64>>, demo: bool) -> Result<()> {
    let path = file.canonicalize()?;
    if !path.is_file() {
        return Err("Choose a local file.".into());
    }
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg",
            "-select_streams",
            "V:0",
            "-show_entries",
            "stream=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(&path)
        .output()?;
    let seconds = std::str::from_utf8(&probe.stdout)?
        .trim()
        .split(',')
        .next()
        .unwrap_or_default()
        .parse::<f64>()?;
    if !probe.status.success() || !seconds.is_finite() || seconds <= 0. {
        return Err("Could not read the video duration.".into());
    }
    let mut src = Source::file(&path, (1000. * seconds).ceil() as u64)?;
    if let Some(r) = range {
        src = src.within(r)?
    }
    let stop = AtomicBool::new(false);
    let session = Session::prepare(Path::new("ffmpeg"), src, &stop, |_, _| {})?;
    for s in session.samples() {
        println!(
            "{} · scene {} · {} µs · {}×{} · {} bytes",
            s.id,
            s.scene,
            s.at_us,
            s.size[0],
            s.size[1],
            s.png.len()
        );
    }
    if !demo {
        return Ok(());
    }

    // Simulate known regions only on the bundled synthetic fixture. No
    // user-provided file is ever assigned these roles.
    let b=session.package(json!({"language":"vi","intent":"Đo màu và cỡ chữ giá cùng nền bảng giá.","mode":"inspect"}),8*1024*1024)?;
    let region = |bounds: [f64; 4]| {
        session
            .samples()
            .iter()
            .map(|s| json!({"sample":s.id,"box":bounds}))
            .collect::<Vec<_>>()
    };
    let reply = json!({"schema":"brand-video.v1","session":b.request()["session"],"revision":1,"name":"Mây",
        "items":[{"key":"price","kind":"text","role":"Giá bán","measure":["fill","size","center"],
        "evidence":region([0.247,0.689,0.506,0.058]),"reason":"Chữ giá lặp lại.","caution":""},
        {"key":"panel","kind":"color","role":"Nền bảng giá","measure":["fill"],"evidence":region([0.15,0.6875,0.05,0.0625]),
        "reason":"Nền phẳng trong bảng giá.","caution":""}],"question":null,"missing":[]});
    println!(
        "Simulated observations · {} bytes prepared locally",
        b.bytes()?.len()
    );
    let results = b.measure(&reply.to_string(), &Typeface::inter(), &stop)?;
    for item in results.items {
        for p in item.properties {
            println!(
                "{} · {:?} · {:?} · {:?} · {}",
                item.key, p.measure, p.status, p.value, p.reason
            );
        }
        if let Some(t) = item.trial {
            println!("Substitute font · {}", t.font);
            for line in [t.short, t.long] {
                println!(
                    "{} · {:.1} × {:.1} px · overflow {}",
                    line.text, line.width_px, line.height_px, line.overflow
                );
            }
        }
    }
    Ok(())
}

pub fn run(args: &[OsString]) -> Result<()> {
    match args{
        [cmd] if cmd=="demo"=>inspect(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/brand_video/cases/1.mp4"),None,true),
        [cmd,file] if cmd=="sample"=>inspect(Path::new(file),None,false),
        [cmd,file,start,end] if cmd=="sample"=>inspect(Path::new(file),Some(start.to_string_lossy().parse()?..end.to_string_lossy().parse()?),false),
        _=>Err("Use prepare NEW_DIRECTORY, grade ANSWER_DIRECTORY, demo, or sample FILE [START_MS END_MS].".into())
    }
}
