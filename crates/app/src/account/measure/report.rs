use super::*;
pub fn write(path: &Path, value: &impl Serialize) {
    let tmp = path.with_extension("partial");
    fs::write(&tmp, serde_json::to_vec_pretty(value).unwrap()).unwrap();
    fs::rename(tmp, path).unwrap()
}
pub fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn redact(mut s: String) -> String {
    for name in [
        "emotion studio",
        "claude code",
        "emotion",
        "claude",
        "codex",
        "anthropic",
        "openai",
    ] {
        while let Some(i) = s.to_ascii_lowercase().find(name) {
            s.replace_range(i..i + name.len(), "Assistant")
        }
    }
    s
}
fn median(mut v: Vec<f64>) -> String {
    if v.is_empty() {
        return "—".into();
    }
    v.sort_by(f64::total_cmp);
    format!("{:.2}", (v[v.len() / 2] + v[(v.len() - 1) / 2]) / 2.)
}
fn summary(rows: &[Row]) -> String {
    let mut s = String::from(
        "# Run summary\n\nMedians use known values only. Open rate includes all attempts.\n\n|Agent|Model calls ≤7|Tools before edit ≤2|Seconds <135|Opens 100%|First save (s)|Tools|Tokens|Credits|\n|---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    for name in ["Emotion", "Claude", "Codex"] {
        let group: Vec<_> = rows.iter().filter(|r| r.agent == name).collect();
        if group.is_empty() {
            continue;
        }
        let med = |f: fn(&Row) -> Option<f64>| median(group.iter().filter_map(|r| f(r)).collect());
        let rate = 100. * group.iter().filter(|r| r.opens).count() as f64 / group.len() as f64;
        s += &format!(
            "|{name}|{}|{}|{}|{rate:.1}%|{}|{}|{}|{}|\n",
            med(|r| r.calls.map(|v| v as f64)),
            med(|r| r.prior.map(|v| v as f64)),
            med(|r| Some(r.seconds)),
            med(|r| r.first),
            med(|r| Some(r.tools as f64)),
            med(|r| r.tokens.map(|v| v as f64)),
            med(|r| r.credits.map(|v| v as f64))
        );
    }
    for c in cases() {
        let mut group = rows.iter().filter(|r| r.id == c.id).peekable();
        if group.peek().is_none() {
            continue;
        }
        s += &format!(
            "\n## {} · {}\n\n{}\n\n|Agent|End|Seconds|First save|Calls|Tools|Before edit|Opens|Review|Locks|Undo|Check|\n|---|---|---|---|---|---|---|---|---|---|---|---|\n",
            c.id,
            c.category,
            c.words.replace('<', "&lt;")
        );
        for r in group {
            let num = |n: Option<usize>| n.map(|n| n.to_string()).unwrap_or_default();
            s += &format!(
                "|{}|{}|{:.2}|{}|{}|{}|{}|{}|{}|{}|{}|{}|\n",
                r.agent,
                r.end,
                r.seconds,
                r.first.map(|n| format!("{n:.2}")).unwrap_or_default(),
                num(r.calls),
                r.tools,
                num(r.prior),
                r.opens,
                r.review,
                r.locked,
                r.undo.map(|v| v.to_string()).unwrap_or_default(),
                r.passed
            )
        }
    }
    s
}

pub fn publish(root: &Path, rows: &[Row]) {
    write(&root.join("results.json"), &rows);
    fs::write(root.join("summary.md"), summary(rows)).unwrap();
    blind(root, rows);
}

/// Every request by id, with its kind and the words the person wrote.
fn known() -> Vec<[String; 3]> {
    let words = |c: &Case| {
        let said = [Some(&c.words), c.next.as_ref(), c.answer.as_ref()];
        let said: Vec<_> = said.into_iter().flatten().cloned().collect();
        said.join(" / ")
    };
    let mut all: Vec<_> = cases()
        .iter()
        .map(|c| [c.id.clone(), c.category.clone(), words(c)])
        .collect();
    let templates = templates::cases().into_iter();
    all.extend(templates.map(|c| [c.id, "template".into(), format!("{} / {}", c.vi, c.en)]));
    all
}

/// Versions of each request under letters, for somebody who must not know who made them.
pub fn blind(root: &Path, rows: &[Row]) {
    const LETTERS: [&str; 6] = ["A", "B", "C", "D", "E", "F"];
    let path = root.join("key.json");
    let mut key = if path.exists() {
        read(&path)
    } else {
        json!({})
    };
    let mut page = vec![];
    for [id, _, words] in known() {
        let mut group: Vec<_> = rows.iter().filter(|r| r.id == id).collect();
        if group.is_empty() {
            continue;
        }
        let frames = group[0].frames;
        group.sort_by_cached_key(|_| uuid::Uuid::new_v4());
        let mut versions = BTreeMap::new();
        for r in group {
            let order = &mut key[&id];
            let letter = LETTERS
                .into_iter()
                .find(|&l| order[l] == r.agent)
                .or_else(|| LETTERS.into_iter().find(|&l| order[l].is_null()))
                .unwrap();
            order[letter] = json!(r.agent);
            let relative = format!("views/{id}/{letter}");
            let dest = root.join(&relative);
            if !dest.exists() {
                fs::create_dir_all(&dest).unwrap();
                let source = root.join(format!("{id}-{}", r.agent));
                for phase in ["before", "after"] {
                    for i in 0..3 {
                        let name = format!("{phase}{i}.png");
                        if source.join(&name).is_file() {
                            fs::copy(source.join(&name), dest.join(name)).unwrap();
                        }
                    }
                }
            }
            versions.insert(
                letter,
                json!({"letter":letter,"path":relative,"answer":redact(r.answer.clone())}),
            );
        }
        page.push(json!({"id":id,"words":words,"frames":frames,"versions":versions.into_values().collect::<Vec<_>>()}))
    }
    write(&path, &key);
    let html = include_str!("blind.html")
        .replace("__DATA__", &json!(page).to_string().replace('<', "\\u003c"));
    fs::write(root.join("blind.html"), html).unwrap()
}
fn evaluate(key: &Value, choices: &Value) -> Value {
    let mut stats: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut lost = BTreeMap::<String, Vec<&str>>::new();
    for [id, category, _] in known() {
        let Some(agents) = key[&id].as_object() else {
            continue;
        };
        let score = |letter: &str| match choices[&id][letter]["choice"].as_str()? {
            "Best" => Some(2),
            "Equal" => Some(1),
            "Unusable" => Some(0),
            _ => None,
        };
        for (l, a) in agents {
            for (r, b) in agents {
                let (a, b) = (a.as_str().unwrap(), b.as_str().unwrap());
                if a == b {
                    continue;
                }
                if let (Some(x), Some(y)) = (score(l), score(r)) {
                    for cat in [category.as_str(), "all"] {
                        stats.entry(format!("{cat} | {a} vs {b}")).or_default()[if x > y {
                            0
                        } else if x == y {
                            1
                        } else {
                            2
                        }] += 1;
                    }
                    if x < y && a == "Emotion" {
                        lost.entry(id.clone()).or_default().push(b)
                    }
                }
            }
        }
    }
    json!({"columns":["wins","equals","losses"],"pairs":stats,"lost":lost})
}
#[test]
fn prepared_choices() {
    let key = json!({"title":{"A":"Claude","B":"Emotion","C":"Codex"}});
    let choices =
        json!({"title":{"A":{"choice":"Best"},"B":{"choice":"Equal"},"C":{"choice":"Equal"}}});
    let result = evaluate(&key, &choices);
    assert_eq!(
        result["pairs"]["core | Emotion vs Claude"],
        json!([0, 0, 1])
    );
    assert_eq!(result["pairs"]["all | Emotion vs Codex"], json!([0, 1, 0]));
    assert_eq!(
        result["pairs"]["core | Claude vs Emotion"],
        json!([1, 0, 0])
    );
    assert_eq!(result["lost"]["title"], json!(["Claude"]));
    assert_eq!(
        redact("EMOTION / Claude Code / Codex".into()),
        "Assistant / Assistant / Assistant"
    );
}
#[test]
#[ignore = "offline choices and key"]
fn judge() {
    let id = required("RESUME");
    assert!(id.bytes().all(|v| v.is_ascii_digit()));
    let root = output().join(id);
    let result = evaluate(
        &read(&root.join("key.json")),
        &read(Path::new(&required("CHOICES"))),
    );
    write(&root.join("judgement.json"), &result);
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
}
