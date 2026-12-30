//! A single Chat instruction can request several images even when the account
//! supports one per job. Only a live, uninterrupted batch may start another.
use super::*;
use jobs::ImageBatch;

pub(super) struct Remaining {
    after: String,
    intent: Intent,
    inputs: Vec<Input>,
}

// A split creates additional chargeable jobs. Require the user's own quantity
// as well as the tool's count. Ignore quoted examples and ambiguous quantities.
pub(super) fn quantity(words: &str) -> Option<u32> {
    use unicode_normalization::UnicodeNormalization;
    let text = crate::local_tools::unquoted(&words.nfc().collect::<String>())?.to_lowercase();
    let words: Vec<_> = text
        .split_whitespace()
        .map(|w| w.trim_end_matches([',', '.', '!']))
        .collect();
    if text.contains('?')
        || words.iter().any(|w| {
            matches!(
                *w,
                "not"
                    | "don't"
                    | "don’t"
                    | "never"
                    | "instead"
                    | "if"
                    | "or"
                    | "không"
                    | "đừng"
                    | "chớ"
                    | "nếu"
                    | "hoặc"
                    | "chưa"
            )
        })
    {
        return None;
    }
    // Only accept a direct request, optionally preceded by a reference.
    // Preserve accents. Vietnamese “anh” and “ảnh” mean different things.
    let mut outputs = words.windows(2).enumerate().filter_map(|(i, pair)| {
        let n = match pair[0] {
            "one" | "một" => 1,
            "two" | "hai" => 2,
            "three" | "ba" => 3,
            "four" | "bốn" => 4,
            n => n.parse::<u32>().ok()?,
        };
        let noun = match &words[i + 1..] {
            ["tấm" | "bức", "ảnh" | "hình", ..] => true,
            // Bare “hình” also counts shapes in a single image. Limit its use
            // to clear output phrases, never e.g. “vẽ 2 hình tròn”.
            ["hình"] | ["hình", "ảnh" | "người" | "riêng" | "khác", ..] => true,
            [noun, ..] => {
                matches!(*noun, "ảnh" | "images" | "photos" | "pictures")
                    || n == 1 && matches!(*noun, "hình" | "tranh" | "image" | "photo" | "picture")
            }
            _ => false,
        };
        noun.then_some((i, n))
    });
    let (i, n) = outputs.next()?;
    if outputs.next().is_some()
        || !(2..=16).contains(&n)
        || words.windows(2).any(|w| {
            matches!(
                w,
                ["trên" | "vào" | "lên", "ảnh" | "hình"] | ["in" | "on", "one" | "1"]
            )
        })
    {
        return None;
    }
    let mut prefix = &words[..i];
    if matches!(prefix.first(), Some(&("use" | "using" | "dùng" | "lấy"))) {
        let sep = prefix.iter().position(|w| matches!(*w, "to" | "để"))?;
        prefix = &prefix[sep + 1..];
    }
    if let ["please" | "hãy", rest @ ..] = prefix {
        prefix = rest;
    }
    matches!(
        prefix,
        ["make" | "create" | "generate" | "draw" | "tạo" | "vẽ" | "làm"]
            | ["tạo", "ra"]
            | ["tạo" | "vẽ" | "làm", "cho", "tôi" | "mình"]
    )
    .then_some(n)
}

pub(super) fn split_count(words: &str, count: u32, limit: u32) -> Answer<Option<u32>> {
    let requested = quantity(words);
    if requested.is_some_and(|n| n != count) {
        return Err("Nothing submitted. Check the requested number of output images and pass that total in count once.".into());
    }
    if count <= 1 || count <= limit {
        return Ok(None);
    }
    if requested != Some(count) {
        return Err(
            "Multiple jobs require an explicit image count in the request. Nothing submitted."
                .into(),
        );
    }
    Ok(Some(count))
}

#[test]
fn split_only_explicit_output_counts() {
    for words in [
        "DÙng hình này để tạo ra 2 hình người mặc đồ",
        "Tạo cho tôi hai ảnh",
        "Make two images of a sunrise",
        "Generate 2 photos.",
    ] {
        assert_eq!(quantity(words), Some(2), "{words}");
        assert_eq!(split_count(words, 2, 1).unwrap(), Some(2));
        assert_eq!(split_count(words, 2, 2).unwrap(), None);
        assert!(split_count(words, 1, 1).is_err());
    }
    for words in [
        "Ghép 2 ảnh thành một",
        "Make a collage from two images",
        "Đừng tạo 2 hình",
        "Không tạo hai ảnh",
        "Make an image of 2 people",
        "Write “generate 2 images”",
        "Make two images or 3 photos",
        "Generate 2 images?",
        "Generate 30 images",
        "Make 2 images if possible",
        "Tạo 2 anh em đang chơi bóng trong một bức ảnh",
        "Vẽ 2 bức tường trong cùng một ảnh",
        "Vẽ 2 hình tròn lên ảnh này",
        "Vẽ 2 hình chữ nhật trong cùng một ảnh",
        "Vẽ 2 hình người trong một bức ảnh",
        "Tạo 2 hình tam giác",
        "Make two pictures in one photo",
        "Tạo hai tấm vé mời trong một ảnh",
        "Write a title that says Generate 2 images",
    ] {
        assert_eq!(quantity(words), None, "{words}");
        assert_eq!(split_count(words, 1, 1).unwrap(), None);
        assert!(split_count(words, 2, 1).is_err());
    }
}

impl Managed {
    // A paid job can outlast the agent's wait budget. A later turn must
    // neither restart the batch nor cancel it when that later turn stops.
    pub(crate) fn cancel_batch(&mut self, item: Option<&Item>) {
        if let Some(Item::You(message)) = item
            && let Some(r) = self.remaining.as_ref().and_then(|p| self.row(&p.after))
            && message
                .0
                .iter()
                .any(|m| m.generation.as_deref() == Some(r.chat_key()))
        {
            self.remaining = None;
        }
    }
    pub(super) fn start_chat_generation(
        &mut self,
        ctx: Context,
        row: Record,
        intent: Intent,
        inputs: Vec<Input>,
    ) {
        if row.batch.as_ref().is_some_and(|b| b.number < b.total) {
            self.remaining = Some(Remaining {
                after: row.key.clone(),
                intent: intent.clone(),
                inputs: inputs.clone(),
            });
        }
        self.run(ctx, row, Work::Create(Box::new((intent, inputs, None))));
    }
    pub(super) fn stop_after(&mut self, key: &str) {
        if self.remaining.as_ref().is_some_and(|r| r.after == key) {
            self.remaining = None;
        }
    }
    pub fn latest(&self, key: &str) -> Option<&Record> {
        let row = self.row(key)?;
        if row.batch.is_none() {
            return Some(row);
        }
        self.rows
            .iter()
            .filter(|r| r.chat_key() == row.chat_key())
            .max_by_key(|r| r.batch.as_ref().map(|b| b.number))
    }
    pub fn imported(&self, row: &Record) -> Vec<&Record> {
        let mut done: Vec<_> = self
            .rows
            .iter()
            .filter(|r| r.chat_key() == row.chat_key() && r.phase == Phase::Imported)
            .collect();
        done.sort_by_key(|r| r.batch.as_ref().map(|b| b.number));
        done
    }
    pub(super) fn report(&self, key: &str) -> Answer<Value> {
        let row = self.latest(key).ok_or(SIGN_IN)?;
        let mut result = row.report();
        if let Some(batch) = &row.batch {
            result["operation"] = json!(batch.root);
            result["requested"] = json!(batch.total);
            let mut outputs = vec![];
            for r in self.imported(row) {
                for output in &r.outputs {
                    let mut v = json!(output);
                    v["index"] = json!(outputs.len());
                    outputs.push(v);
                }
            }
            if matches!(row.phase, Phase::Imported | Phase::Failed)
                && !outputs.is_empty()
                && outputs.len() < batch.total as usize
            {
                result["state"] = json!("Partial");
                result["next"] = json!(format!(
                    "Saved {} of {} images to Media. Report this count and why generation stopped. Never resubmit.",
                    outputs.len(),
                    batch.total
                ));
            } else if row.phase == Phase::Imported {
                result["next"] = json!(
                    "All images saved to project Media. For a video edit, arrange these assets as clips with timing appropriate to the request."
                );
            }
            result["outputs"] = Value::Array(outputs);
        }
        Ok(result)
    }
}

impl Studio {
    /// Consume this authorization before doing anything fallible. Neither a
    /// recovery lookup nor opening a project reconstructs it from disk.
    pub(super) fn next_image(&mut self, previous: &Record) -> Answer<()> {
        let m = &mut self.ai.managed;
        if m.remaining.as_ref().is_none_or(|r| r.after != previous.key) {
            return Ok(());
        }
        let Some(remaining) = m.remaining.take() else {
            return Ok(());
        };
        let Some(batch) = &previous.batch else {
            return Ok(());
        };
        if previous.phase != Phase::Imported
            || previous.outputs.len() != 1
            || !previous.chat
            || batch.number >= batch.total
        {
            return Ok(());
        }
        let Remaining { intent, inputs, .. } = remaining;
        let ctx = self.ready(&intent, &inputs)?;
        if ctx.owner != previous.owner
            || ctx.api.scope != previous.scope
            || ctx.project != previous.project
        {
            return Err("Return to the original project and account.".into());
        }
        let mut row = Record::new(&ctx, &intent, &inputs, true)?;
        row.batch = Some(ImageBatch {
            number: batch.number + 1,
            ..batch.clone()
        });
        // Recheck the same price and policy before any further upload.
        row.terms = previous.terms.clone();
        row.save(&ctx)?;
        self.ai
            .managed
            .start_chat_generation(ctx, row, intent, inputs);
        Ok(())
    }
}
