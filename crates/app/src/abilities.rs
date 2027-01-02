//! User-facing goals. Adding a Studio operation never adds a chat suggestion.
//! Only stable IDs are persisted. Instructions and readiness come from this build.
use crate::{chat_local::Options, local_tools::Op, request::Attachment, studio::Studio};
use emotion_ai_core::{Config, Task};
use emotion_project::{Content, Media};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Audio,
    Video,
    Publish,
}

pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub description: &'static str,
    pub keywords: &'static str,
    pub instruction: &'static str,
    pub needs_words: bool,
}

// Keep the serialized ID, prompt ID and menu entry together.
macro_rules! catalog {
    ($($variant:ident => $id:literal, $group:ident, $name:literal, $words:literal,
       $description:literal, $keywords:literal, $instruction:literal;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum Ability { $(#[serde(rename=$id)] $variant,)+ }
        impl Ability {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];
            pub fn spec(self) -> &'static Spec {
                match self { $( Self::$variant => &Spec {
                    id: $id, name: $name, group: Group::$group, description: $description,
                    keywords: $keywords, instruction: $instruction, needs_words: $words,
                },)+ }
            }
        }
    };
}
catalog! {
    Voiceover => "voiceover", Audio, "Voiceover", true,
    "Narration or dialogue", "voice over speech tts dialogue đọc lời giọng nói hội thoại thuyết minh lồng tiếng",
    "Use studio ai list and voices. Use one speech step per line with after for consecutive voices, or dialogue if offered. Preserve supplied words, voice assignments and timing. Use studio ai generate. Use the enabled source directly without approval. Omit unspecified voice and target.";
    Music => "music", Audio, "Music", true,
    "Generate a soundtrack", "nhạc nền soundtrack background music bgm",
    "Generate music with studio ai generate. Match mood, length and placement to the requested scene. The local music step only changes volume.";
    SoundEffects => "sound-effects", Audio, "Sound effects", true,
    "Generate sounds for a scene", "sfx sound fx hiệu ứng âm thanh tiếng động",
    "Use studio ai generate for sound effects. Match each cue to its event with at_ms and duration_ms. audio-fx only normalizes existing audio.";
    CleanAudio => "clean-audio", Audio, "Clean audio", false,
    "Denoise or normalize sound", "clean sound denoise normalize lọc nhiễu khử ồn làm sạch âm thanh chuẩn hóa",
    "Identify one imported recording with sound. Use clean for noise reduction or audio-fx for normalization. Preserve the original.";
    Captions => "captions", Video, "Captions", false,
    "Import or transcribe subtitles", "subtitles transcript transcribe align srt vtt phụ đề chép lời đồng bộ lời",
    "Import supplied SRT or VTT with captions. For local transcription use transcribe. For requested provider transcription or alignment use studio ai propose with a project audio asset. Respect pinned caption styles.";
    RemoveBackground => "remove-background", Video, "Remove background", false,
    "Cut out a still image", "cutout cut out xóa nền tách nền xoá phông xóa phông",
    "Use cutout on one imported still image clip. Identify the intended image first. This tool cannot process video.";
    Multicam => "multicam", Video, "Multicam", false,
    "Sync or cut camera angles", "cameras sync multi cam đồng bộ camera nhiều góc máy chuyển góc",
    "Use sync for two recordings with sound. Use cameras for two synced video angles crossing the playhead on different tracks. Check sync before cutting.";
    Storyboard => "storyboard", Video, "Storyboard", true,
    "Build editable scenes", "story board scenes phân cảnh kịch bản dựng cảnh",
    "Plan scenes with fframes-video. For editable text scenes use storyboard with one line per scene and duration in frames. Preserve the script and requested timing.";
    CreateImage => "create-image", Video, "Generate an image", true,
    "Create or edit an image with Emotion credits", "ảnh hình tạo ảnh image gen edit photo",
    "Use studio ai visual, then studio ai image for the requested image using only authorized references. Save to Media. Place only on explicit request.";
    CreateVideo => "create-video", Video, "Generate a video", true,
    "Create, edit or extend video with Emotion credits", "tạo video kéo dài nối phim video gen edit extend",
    "Use studio ai visual, then studio ai video for the requested video. Keep source and audio choices. Place only on explicit request.";
    VideoTemplate => "video-template", Video, "Video template", false,
    "Save this video as a template or fill one", "template series format khuôn mẫu video mẫu làm giống video này dùng lại khung thay cảnh quay hàng tuần",
    "Follow studio skill video-template. To save, use studio template facts then save. To make a video, use list, show and fill. Studio automatically checks and saves new templates.";
    Cover => "cover", Publish, "Cover", false,
    "Make a picture to post the video with", "thumbnail poster ảnh bìa ảnh thu nhỏ hình nền video",
    "Follow studio skill social-post. Change only cover in project.json. Look at it with studio cover before you finish.";
    SocialPost => "social-post", Publish, "Post", false,
    "Write the title and description", "social caption youtube tiktok instagram hashtag tiêu đề mô tả bài đăng nội dung đăng",
    "Follow studio skill social-post. Change only post in project.json. Check its length with studio check.";
}

impl Ability {
    pub fn native(self) -> &'static str {
        match self {
            Self::Cover => "Use edit_project for cover only and look with cover true if available.",
            Self::SocialPost => {
                "Use edit_project for the post title and description only. Check the length."
            }
            Self::Storyboard => {
                "Use run_tool with storyboard, one line per scene and duration in frames. Preserve the script and timing."
            }
            Self::Music => {
                "Use generate for music. Match mood, duration and placement. The music step only changes volume."
            }
            Self::SoundEffects => {
                "Use generate for sound effects, matching each event with at_ms and duration_ms."
            }
            Self::Voiceover => {
                "Use generate list and voices for narration or dialogue. Honor the voice and timing. Use generate action generate with a speech.generate.v1 array directly. Chain lines with after (prior index from zero). Omit unspecified voice and target. No approval needed."
            }
            Self::Captions => {
                "Use run_tool captions for SRT or VTT and transcribe for local transcription. For provider transcription or alignment use generate propose. Respect pinned styles."
            }
            Self::CreateImage => {
                "Use generate visual then image with authorized references. Save to Media. Place only on explicit request."
            }
            Self::CreateVideo => {
                "Use generate visual then video. Keep source and audio choices. Place only on explicit request."
            }
            Self::VideoTemplate => {
                "Use guide template, then the template tool. Studio automatically checks and saves new templates."
            }
            Self::Multicam | Self::RemoveBackground | Self::CleanAudio => self.spec().instruction,
        }
    }
    pub fn instruction(self) -> String {
        let spec = self.spec();
        format!(
            r#"<ability id="{}">{}</ability>"#,
            spec.id, spec.instruction
        )
    }
}

// Per-open facts only. No provider calls, network probes, decoding or file reads.
#[derive(Default)]
pub struct Context {
    empty: bool,
    script: bool,
    audio: bool,
    image: bool,
    videos: usize,
    sound_sources: usize,
    has_image: bool,
}
impl Context {
    pub fn capture(s: &Studio, before: &str) -> Self {
        let doc = s.history.project();
        let mut ctx = Self {
            empty: doc.clips.is_empty(),
            script: before
                .lines()
                .filter(|l| !l.trim().is_empty())
                .take(2)
                .count()
                == 2,
            ..Self::default()
        };
        for a in &doc.assets {
            if s.media.is_missing(&a.id) {
                continue;
            }
            ctx.videos += usize::from(matches!(a.media, Media::Video { .. }));
            ctx.sound_sources += usize::from(a.media.has_sound());
            ctx.has_image |= matches!(a.media, Media::Image { .. });
            if ctx.has_image && ctx.sound_sources >= 2 && ctx.videos >= 2 {
                break;
            }
        }
        let pinned: std::collections::HashSet<_> = s
            .chat
            .attachments
            .iter()
            .filter_map(Attachment::time)
            .flat_map(|t| t.ids())
            .collect();
        let count = if pinned.is_empty() {
            s.timeline.selected.len()
        } else {
            pinned.len()
        };
        if count > 0 {
            let selected = doc.clips.iter().filter(|clip| {
                if pinned.is_empty() {
                    s.timeline.selected.contains(&clip.id)
                } else {
                    pinned.contains(clip.id.as_str())
                }
            });
            for clip in selected.take(count) {
                ctx.image |= matches!(clip.content, Content::Image { .. });
                ctx.audio |= matches!(clip.content, Content::Audio { .. });
                ctx.script |= matches!(clip.content, Content::Text { .. });
            }
        }
        for pin in &s.chat.attachments {
            if let Attachment::Asset { id, .. } = pin
                && let Some(a) = doc.asset(id)
            {
                ctx.audio |= matches!(a.media, Media::Audio { .. });
                ctx.image |= matches!(a.media, Media::Image { .. });
            }
        }
        ctx
    }

    fn rank(&self, a: Ability) -> u8 {
        use Ability::*;
        match a {
            CleanAudio if self.audio => 0,
            Captions if self.audio => 1,
            RemoveBackground if self.image => 0,
            Voiceover if self.script => 1,
            Storyboard if self.script => 2,
            Multicam if self.videos >= 2 => 3,
            Storyboard if self.empty => 4,
            Voiceover | Music if self.empty => 5,
            _ => 6,
        }
    }

    // Keep each section contiguous. Preserve catalog order on ties.
    pub fn ordered(&self) -> Vec<Ability> {
        let mut list = Ability::ALL.to_vec();
        let first = list
            .iter()
            .min_by_key(|a| self.rank(**a))
            .map(|a| a.spec().group);
        list.sort_by_key(|a| {
            let group = a.spec().group;
            (Some(group) != first, group, self.rank(*a))
        });
        list
    }

    pub fn hint(
        &self,
        ability: Ability,
        config: Option<&Config>,
        local: &Options,
    ) -> Option<String> {
        use Ability::*;
        let offers = |task| config.is_some_and(|c| c.offers(task).next().is_some());
        let hint = match ability {
            Voiceover if !offers(Task::Speech) && !offers(Task::Dialogue) => {
                "Enable speech in Voice & Audio"
            }
            Music if !offers(Task::Music) => "Enable music in Voice & Audio",
            SoundEffects if !offers(Task::Sound) => "Enable SFX in Voice & Audio",
            CleanAudio if self.sound_sources == 0 => "Add a recording with sound",
            CleanAudio => return local.setup(Op::Clean),
            Captions if !offers(Task::Transcribe) && local.setup(Op::Transcribe).is_some() => {
                "Use SRT/VTT or set up Whisper"
            }
            RemoveBackground => {
                return local
                    .setup(Op::Cutout)
                    .or_else(|| (!self.has_image).then(|| "Add a still image".into()));
            }
            Multicam if self.videos < 2 && self.sound_sources < 2 => "Add two recordings to sync",
            Multicam if self.videos < 2 => return local.setup(Op::Sync),
            Cover | SocialPost if self.empty => "Add clips to the video first",
            _ => return None,
        };
        Some(hint.into())
    }
}

#[cfg(test)]
mod tests {
    use super::{Ability::*, *};

    #[test]
    fn catalog_has_stable_unique_ids_and_no_group_interleaving() {
        let mut ids = std::collections::HashSet::new();
        assert_eq!(Ability::ALL.len(), 13);
        for &a in Ability::ALL {
            let id = a.spec().id;
            assert!(ids.insert(id));
            assert_eq!(serde_json::to_value(a).unwrap(), id);
            assert!(a.instruction().contains(&format!("id=\"{id}\"")));
        }
        for (ctx, first) in [
            (
                Context {
                    empty: true,
                    ..Default::default()
                },
                Storyboard,
            ),
            (
                Context {
                    script: true,
                    empty: true,
                    ..Default::default()
                },
                Voiceover,
            ),
            (
                Context {
                    audio: true,
                    ..Default::default()
                },
                CleanAudio,
            ),
            (
                Context {
                    image: true,
                    ..Default::default()
                },
                RemoveBackground,
            ),
            (
                Context {
                    videos: 2,
                    ..Default::default()
                },
                Multicam,
            ),
        ] {
            let rows = ctx.ordered();
            assert_eq!(rows[0], first);
            assert_eq!(rows.len(), Ability::ALL.len());
            assert_eq!(
                rows.windows(2)
                    .filter(|w| w[0].spec().group != w[1].spec().group)
                    .count(),
                2
            );
        }
    }

    #[test]
    fn offline_catalog_remains_discoverable() {
        let ctx = Context::default();
        let local = Options::default();
        assert!(
            ctx.hint(Music, None, &local)
                .unwrap()
                .contains("Voice & Audio")
        );
        assert!(ctx.hint(Multicam, None, &local).unwrap().contains("two"));
        assert!(ctx.hint(Storyboard, None, &local).is_none());
        assert!(Voiceover.spec().needs_words && SoundEffects.spec().needs_words);
        assert!(!CleanAudio.spec().needs_words);
        assert!(!Cover.spec().needs_words && !SocialPost.spec().needs_words);
    }
}
