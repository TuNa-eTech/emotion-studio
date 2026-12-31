//! Offline skill evaluation on fixed videos, without an account or a provider.
//! cargo run -p emotion-library --example brand_video -- prepare OUT
//! cargo run -p emotion-library --example brand_video -- grade OUT/C
mod local;
mod score;

use emotion_library::brand::video::Packet;
use std::{env, error::Error, fs, io::Read, path::Path, process::Command};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const PACKETS: [&str; 4] = [
    include_str!("cases/1.json"),
    include_str!("cases/2.json"),
    include_str!("cases/3.json"),
    include_str!("cases/4.json"),
];
const SKILL: &str =
    include_str!("../../project-template/.agents/skills/brand-kit-from-video/SKILL.md");
const CONTRACT: &str = include_str!(
    "../../project-template/.agents/skills/brand-kit-from-video/references/contract.md"
);

fn routes() -> Vec<(bool, String)> {
    serde_json::from_str(include_str!("cases/routing.json")).expect("routing cases")
}

// Only the bundled synthetic videos. Never decode a user path here.
fn prepare(root: &Path) -> Result<()> {
    fs::create_dir(root)?;
    let baseline = root.join("B");
    let skill = root.join("C");
    let inputs = routes()
        .into_iter()
        .map(|(_, prompt)| prompt)
        .collect::<Vec<_>>();
    for dir in [&baseline, &skill] {
        fs::create_dir_all(dir.join("references"))?;
        fs::write(dir.join("references/contract.md"), CONTRACT)?;
        fs::write(
            dir.join("routing.json"),
            serde_json::to_string_pretty(&inputs)?,
        )?;
    }
    fs::write(skill.join("SKILL.md"), SKILL)?;
    for (index, body) in PACKETS.iter().enumerate() {
        let n = index + 1;
        let packet = Packet::parse(body)?;
        let video = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("examples/brand_video/cases/{n}.mp4"));
        for dir in [&baseline, &skill] {
            fs::write(dir.join(format!("{n}.json")), body)?;
        }
        for s in packet.samples() {
            let name = format!("{}.png", s.id);
            let png = baseline.join(&name);
            let status = Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-n",
                    "-ss",
                    &format!("{}ms", s.at_ms),
                    "-protocol_whitelist",
                    "file",
                    "-i",
                ])
                .arg(&video)
                .args(["-frames:v", "1"])
                .arg(&png)
                .status()?;
            if !status.success() {
                return Err(format!("Cannot decode fixture {n}.").into());
            }
            let info =
                png::Decoder::new(std::io::BufReader::new(fs::File::open(&png)?)).read_info()?;
            if info.info().size() != (s.width, s.height) {
                return Err(format!("Wrong fixture dimensions for sample {}.", s.id).into());
            }
            fs::copy(png, skill.join(name))?;
        }
    }
    Ok(())
}

fn answer(dir: &Path, id: &str) -> Result<String> {
    let file = dir.join(format!("answer-{id}.json"));
    if !file.symlink_metadata()?.is_file() {
        return Err("Expected a regular answer file.".into());
    }
    let mut raw = String::new();
    fs::File::open(file)?.take(65536).read_to_string(&mut raw)?;
    if raw.len() >= 65536 {
        return Err("Answer exceeds the size limit.".into());
    }
    Ok(raw)
}

fn grade(dir: &Path) -> Result<()> {
    let mut passed = true;
    for (idx, body) in PACKETS.iter().enumerate() {
        let id = (idx + 1).to_string();
        let packet = Packet::parse(body)?;
        let result = answer(dir, &id).and_then(|raw| {
            let review = packet.review(&raw)?;
            score::visual(idx, &packet, &review)?;
            Ok(())
        });
        match result {
            Ok(()) => println!("Case {id} passed automatic checks"),
            Err(reason) => {
                passed = false;
                println!("Case {id} failed — {reason}");
            }
        }
    }
    let actual: Vec<bool> = serde_json::from_str(&answer(dir, "routing")?)?;
    let expected = routes();
    if expected.len() != actual.len() {
        return Err("Wrong number of routing answers.".into());
    }
    let mut fp = vec![];
    let mut missed = vec![];
    for (i, ((want, _), got)) in expected.iter().zip(actual).enumerate() {
        if *want != got {
            if got {
                fp.push(i + 1)
            } else {
                missed.push(i + 1)
            }
        }
    }
    let n = expected.len();
    let correct = n - fp.len() - missed.len();
    println!("Routing {correct}/{n} · false positives {fp:?} · missed {missed:?}");
    if !passed || correct * 10 < n * 9 {
        return Err("Review failed cases before running a new trial.".into());
    }
    println!("Review names, alignment, scope and the reasons manually against the images.");
    Ok(())
}

fn main() -> Result<()> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if let [command, dir] = args.as_slice() {
        if command == "prepare" {
            return prepare(Path::new(dir));
        }
        if command == "grade" {
            return grade(Path::new(dir));
        }
    }
    local::run(&args)
}
