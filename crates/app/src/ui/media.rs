use rune::El;
use rune_kit::Kit;

use super::{empty, icons, side_panel};
use crate::layout::{Panel, Zone};

pub fn view(zone: Zone, k: &Kit) -> El {
    let content = || {
        empty(
            &icons::MEDIA,
            "Chưa có media",
            "Bản này chưa nhập được file.",
            k,
        )
    };
    side_panel(Panel::Media, "Media", &icons::MEDIA, zone, content, k)
}
