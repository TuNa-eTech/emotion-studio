use rune::El;
use rune_kit::Kit;

use super::{empty, icons, side_panel};
use crate::layout::{Panel, Zone};

pub fn view(zone: Zone, k: &Kit) -> El {
    let content = || {
        empty(
            &icons::CHAT,
            "Chưa có trò chuyện",
            "Bản này chưa kết nối với agent.",
            k,
        )
    };
    side_panel(Panel::Chat, "Chat", &icons::CHAT, zone, content, k)
}
