//! The question before the app closes while agents work.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::export::Quitting;
use crate::studio::Studio;

/// Projects that are named. The others are counted.
const NAMED: usize = 3;
/// Room for the longest words.
const HEIGHT: f32 = 216.0;

/// What stops with the app, in words.
fn words(titles: &[String], exporting: bool) -> String {
    let named = titles.iter().take(NAMED).map(|t| format!("“{t}”"));
    let mut named = named.collect::<Vec<_>>();
    match titles.len().saturating_sub(NAMED) {
        0 => {}
        1 => named.push("1 more project".into()),
        more => named.push(format!("{more} more projects")),
    }
    let last = named.pop();
    let places = match (named.is_empty(), last) {
        (_, None) => return "No agent is working any more.".into(),
        (true, Some(last)) => last,
        (false, Some(last)) => format!("{} and {last}", named.join(", ")),
    };
    let agents = match titles.len() {
        1 => "An agent is working in",
        _ => "Agents are working in",
    };
    let export = match exporting {
        true => " The video that is being exported will be discarded.",
        false => "",
    };
    format!("{agents} {places}. Quitting stops the work. Changes made so far stay.{export}")
}

pub fn view(s: &Studio, k: &Kit, over: &mut Vec<El>) {
    if s.quitting != Quitting::Asked {
        return;
    }
    let title = |id: &str| s.projects.title(id).unwrap_or_else(|| "Untitled".into());
    let titles: Vec<_> = s.working_in().into_iter().map(title).collect();
    let (heading, leave) = match titles.len() {
        0 => ("Quit Emotion Studio?".to_owned(), "Quit"),
        1 => ("Stop the agent and quit?".into(), "Stop and quit"),
        n => (format!("Stop {n} agents and quit?"), "Stop and quit"),
    };
    let leave = Button::new(leave)
        .variant(ButtonVariant::Outline)
        .on_press(Studio::stop_and_quit)
        .build(k)
        .key("stop-and-quit");
    let stay = Button::new("Keep working")
        .variant(ButtonVariant::Contrast)
        .on_press(Studio::stay)
        .build(k)
        .key("keep-working");
    Dialog::new("quit-dialog", heading)
        .open(true)
        .width(440.0)
        .height(HEIGHT)
        .body_scrollable(false)
        .body_padded(false)
        .on_close_tx(Studio::stay)
        .child(
            col()
                .w_full()
                .h_full()
                .padding(16.0)
                .gap(12.0)
                .child(
                    text(words(&titles, s.exporter.status().is_some()))
                        .w_full()
                        .grow(1.0)
                        .wrap()
                        .font(k.ty.ui)
                        .color(k.c.text_base),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .justify_end()
                        .child(leave)
                        .child(stay),
                ),
        )
        .build(k, over);
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn names_the_projects_that_stop() {
        let titles = |n: usize| (1..=n).map(|n| format!("P{n}")).collect::<Vec<_>>();
        assert!(words(&titles(1), false).starts_with("An agent is working in “P1”."));
        assert!(words(&titles(2), false).starts_with("Agents are working in “P1” and “P2”."));
        assert!(words(&titles(5), true).contains("“P1”, “P2”, “P3” and 2 more projects."));
        assert!(words(&titles(1), true).contains("discarded"));
    }
}
