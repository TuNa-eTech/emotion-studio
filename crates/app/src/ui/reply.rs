//! An agent's answer, wherever agents answer: words to select and copy, with code put away.

use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{El, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, CopyButton, IconButtonVariant, Kit, Markdown, MarkdownStyle,
};

use super::icons;
use crate::replies::{frame, is_wording, plain, times};
use crate::studio::Studio;

/// One answer. `id` tells it from all others on screen.
pub struct Reply<'a> {
    pub id: String,
    pub words: &'a str,
    /// Whether more of it is to come.
    pub going: bool,
    /// Frames per second and length of the video its times are about.
    pub video: Option<(u32, u32)>,
}

impl Reply<'_> {
    pub fn view(self, s: &Studio, style: &MarkdownStyle, k: &Kit) -> El {
        let mut words = Markdown::new(self.words)
            .streaming(self.going)
            .selectable(true)
            .wrap_anywhere(true);
        // Plain answers are kept between rebuilds, those with a handler are not.
        if self.words.contains("```") || self.words.contains("~~~") {
            words = self.fences(s, words, k);
        }
        let video = self.video.filter(|_| self.words.contains(':'));
        if let Some((fps, duration)) = video {
            words = words.text_links((fps, duration), move |run| times(run, fps, duration));
        }
        if video.is_some() || self.words.contains("](") {
            let is_web = |url: &str| url.starts_with("https://") || url.starts_with("http://");
            words = words
                .link_targets(move |url| is_web(url) || frame(url).is_some())
                .link_help(|url| {
                    Some(match frame(url) {
                        Some(_) => "Go to this time".into(),
                        None => url.to_owned(),
                    })
                })
                .on_link_tx(move |s: &mut Studio, url, tx: &mut Tx| match frame(url) {
                    Some(frame) => s.show_time(frame),
                    None if is_web(url) => {
                        if let Err(error) = tx.open_url(url) {
                            tracing::warn!(%error, "a link in an answer cannot be opened");
                        }
                    }
                    None => {}
                });
        }
        words.render(style).key("words")
    }

    fn fences(&self, s: &Studio, words: Markdown, k: &Kit) -> Markdown {
        let replies = &s.chat.replies;
        let inside = format!("{}/", self.id);
        let ids = replies.open.iter().filter(|id| id.starts_with(&inside));
        let open: Rc<BTreeSet<String>> = Rc::new(ids.cloned().collect());
        let copied = replies.copied().filter(|id| id.starts_with(&inside));
        let copied: Option<Rc<str>> = copied.map(Into::into);
        let k = Rc::new(k.clone());
        let fence = move |card: El, id: String, language: Option<&str>, source: &str| {
            let copied = copied.as_deref() == Some(id.as_str());
            match is_wording(language, source) {
                true => wording(&id, source, copied, &k),
                false => technical(card, &id, source, open.contains(&id), copied, &k),
            }
        };
        let (code, diff) = (Rc::new(fence), inside);
        let (other, id) = (code.clone(), diff.clone());
        words
            .code_frame(move |card, c| {
                code(card, format!("{id}code-{}", c.index), c.language, c.source)
            })
            .diff_frame(move |card, d| {
                other(
                    card,
                    format!("{diff}diff-{}", d.index),
                    Some("diff"),
                    d.source,
                )
            })
    }
}

/// Code, commands and data, which few people want to see: folded into one line.
fn technical(card: El, id: &str, source: &str, open: bool, copied: bool, k: &Kit) -> El {
    let (toggle, words) = (id.to_owned(), source.trim_end().to_owned());
    let head = Button::new("Technical details")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .icon(match open {
            true => &icons::SMALL_DOWN,
            false => &icons::SMALL_RIGHT,
        })
        .on_press(move |s: &mut Studio| s.chat.replies.toggle(&toggle))
        .build(k)
        .key(format!("{id}-open"))
        .expanded(open);
    let copy = open.then(|| button(id, "Copy details", copied, k, move |_| words.clone()));
    col()
        .key(id.to_owned())
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(head)
                .child(el().grow(1.0))
                .children(copy),
        )
        .children(open.then_some(card))
}

/// A script, captions or a title: what the person asked for, ready to take along.
fn wording(id: &str, source: &str, copied: bool, k: &Kit) -> El {
    let words = source.trim_end().to_owned();
    row()
        .key(id.to_owned())
        .w_full()
        .pl(12.0)
        .pr(6.0)
        .py(6.0)
        .gap(6.0)
        .radius(10.0)
        .fill(k.c.pressed)
        .items_start()
        .child(
            text(words.clone())
                .grow(1.0)
                .min_w(0.0)
                .py(3.0)
                .wrap()
                .wrap_anywhere()
                .selectable(true)
                .font(k.ty.ui)
                .color(k.c.text_base),
        )
        .child(button(id, "Copy text", copied, k, move |_| words.clone()))
}

/// An answer about a style or a kit, under the name of who gave it.
pub fn signed(
    s: &Studio,
    id: String,
    name: &str,
    words: &str,
    style: &MarkdownStyle,
    k: &Kit,
) -> El {
    let all = words.to_owned();
    let copy = copy(s, &id, "Copy answer", k, move |_| plain(&all));
    let reply = Reply {
        id: id.clone(),
        words,
        going: false,
        video: None,
    };
    col()
        .key(id)
        .w_full()
        .gap(2.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(name.to_owned())
                        .grow(1.0)
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(copy),
        )
        .child(reply.view(s, style, k))
}

/// Copies what `words` gives when it is pressed.
pub fn copy(
    s: &Studio,
    id: &str,
    help: &str,
    k: &Kit,
    words: impl Fn(&Studio) -> String + 'static,
) -> El {
    button(id, help, s.chat.replies.is_copied(id), k, words)
}

fn button(
    id: &str,
    help: &str,
    copied: bool,
    k: &Kit,
    words: impl Fn(&Studio) -> String + 'static,
) -> El {
    let own = id.to_owned();
    CopyButton::on_press_tx(move |s: &mut Studio, tx: &mut Tx| {
        let words = words(s);
        s.chat.replies.copy(&own, words, tx);
    })
    .copied(copied)
    .label(help)
    .help(help)
    .copied_help("Copied")
    .icon_variant(IconButtonVariant::Ghost)
    .control_size(ControlSize::Small)
    .build(k)
    .key(format!("{id}-copy"))
}
