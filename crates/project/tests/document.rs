//! Checks on the saved form of a project and on clip edits, over generated inputs.

use std::collections::BTreeSet;
use std::sync::Arc;

use emotion_project::{
    Asset, Author, Clip, Content, Cover, DocumentError, Edit, EditError, Gesture, History, Layer,
    Media, Placement, Post, Project, Size, Track,
};
use proptest::prelude::*;

/// The JSON form is what saved projects will contain. A change to this snapshot breaks old files:
/// review it with `cargo insta review` and add a migration if needed.
#[test]
fn the_demo_project_saves_as_this_json() {
    insta::assert_json_snapshot!(Project::demo());
}

#[test]
fn a_locked_track_refuses_edits_to_its_clips() {
    let mut project = Project::demo();
    let mut titles = project
        .tracks
        .iter()
        .find(|t| t.id == "titles")
        .unwrap()
        .clone();
    titles.locked = true;
    project.apply(Edit::SetTrack { track: titles }).unwrap();
    let before = project.clone();
    let locked = Err(EditError::Locked("titles".into()));
    let to = |track: &str| Placement {
        track: track.into(),
        start: 0,
        duration: 10,
        from: 0,
    };

    assert_eq!(
        project.apply(Edit::Remove {
            clip: "title".into()
        }),
        locked
    );
    let out = Edit::Place {
        clip: "title".into(),
        to: to("shapes"),
    };
    assert_eq!(project.apply(out), locked);
    let into = Edit::Place {
        clip: "counter".into(),
        to: to("titles"),
    };
    assert_eq!(project.apply(into), locked);
    assert_eq!(project, before);
}

#[test]
fn a_new_size_keeps_everything_around_the_middle() {
    let mut project = Project::demo();
    for size in [Size::Portrait, Size::Square, Size::Feed, Size::Landscape] {
        let before = project.clone();
        project.apply(Edit::SetSize { size }).unwrap();
        let title = |p: &Project| match p.clip("title").map(|c| c.content.clone()) {
            Some(Content::Text { x, y, .. }) => [x, y],
            _ => unreachable!(),
        };
        for axis in [0, 1] {
            let middle = |p: &Project| p.size.pixels()[axis] as f32 / 2.0;
            assert_eq!(
                title(&before)[axis] - middle(&before),
                title(&project)[axis] - middle(&project)
            );
        }
    }
    assert_eq!(project, Project::demo());
}

/// A cover with words and an image.
fn cover(asset: &str) -> Cover {
    let layer = |id: &str, content| Layer {
        id: id.into(),
        content,
    };
    Cover {
        frame: 45,
        hide_text: true,
        layers: vec![
            layer(
                "logo",
                Content::Image {
                    asset: asset.into(),
                    x: 100.0,
                    y: 80.0,
                    width: 200.0,
                    height: 100.0,
                },
            ),
            layer(
                "headline",
                Content::Text {
                    style: Default::default(),
                    font: None,
                    x: 960.0,
                    y: 800.0,
                    size: 150.0,
                    fill: "#ffffff".into(),
                    text: "Mở đầu".into(),
                },
            ),
        ],
    }
}

fn with_logo() -> Project {
    let mut project = Project::demo();
    let asset = Asset {
        id: "logo".into(),
        name: "logo.png".into(),
        file: "logo.png".into(),
        media: Media::Image {
            width: 200,
            height: 100,
        },
    };
    project.apply(Edit::AddAsset { asset }).unwrap();
    project
}

#[test]
fn a_cover_and_a_post_are_set_undone_and_leave_the_video_alone() {
    let first = Arc::new(with_logo());
    let mut history = History::new(first.clone());
    let post = Post {
        title: "Dựng video bằng Rust".into(),
        description: "Dòng một\n#rust".into(),
    };
    let edits = [
        Edit::SetCover(Some(cover("logo"))),
        Edit::SetPost(post.clone()),
    ];
    assert_eq!(history.edit("Cover", Author::You, edits), Ok(true));
    let project = history.project();
    assert_eq!(project.check(), Ok(()));
    assert_eq!(project.cover, Some(cover("logo")));
    assert_eq!(project.post, post);
    assert_eq!(project.title, first.title);
    assert_eq!(project.clips, first.clips);
    assert_eq!(project.duration, first.duration);
    let json = serde_json::to_string(&**project).unwrap();
    assert_eq!(&serde_json::from_str::<Project>(&json).unwrap(), &**project);

    assert!(history.undo());
    assert_eq!(history.project(), &first);
    assert!(history.redo());
    let edits = [Edit::SetCover(None), Edit::SetPost(Post::default())];
    assert_eq!(history.edit("Remove", Author::You, edits), Ok(true));
    assert_eq!(**history.project(), *first);
}

#[test]
fn a_cover_that_cannot_be_drawn_is_refused_whole() {
    let refused = |change: fn(&mut Cover)| {
        let mut project = with_logo();
        let before = project.clone();
        let mut cover = cover("logo");
        change(&mut cover);
        let refused = project.apply(Edit::SetCover(Some(cover.clone())));
        assert_eq!(project, before);
        // A file with the same cover is refused for the same reason.
        project.cover = Some(cover);
        let error = project.check().unwrap_err();
        assert_eq!(
            refused,
            Err(EditError::Document(project.check().unwrap_err()))
        );
        error
    };
    assert_eq!(
        refused(|c| c.layers[1].id = "logo".into()),
        DocumentError::DuplicateId("logo".into())
    );
    assert_eq!(
        refused(|c| c.layers[0].content = cover("gone").layers[0].content.clone()),
        DocumentError::MissingCoverAsset {
            layer: "logo".into(),
            asset: "gone".into()
        }
    );
    assert!(matches!(
        refused(
            |c| if let Content::Text { font, .. } = &mut c.layers[1].content {
                *font = Some("../escape".into());
            }
        ),
        DocumentError::BadFile(_)
    ));
    let moving = DocumentError::CoverLayer("headline".into());
    assert_eq!(
        refused(|c| c.layers[1].content = Content::Audio {
            asset: "logo".into(),
            from: 0,
            volume: 1.0
        }),
        moving
    );
    assert_eq!(
        refused(|c| c.layers[1].content = Content::FrameCounter {
            x: 0.0,
            y: 0.0,
            size: 40.0,
            fill: "#ffffff".into()
        }),
        moving
    );
}

#[test]
fn a_cover_follows_the_size_and_loses_only_removed_media() {
    let mut project = with_logo();
    let set = Edit::SetCover(Some(cover("logo")));
    project.apply(set).unwrap();
    assert_eq!(project.used_assets().collect::<Vec<_>>(), ["logo"]);

    let landscape = project.clone();
    let size = Size::Portrait;
    project.apply(Edit::SetSize { size }).unwrap();
    let headline = &project.cover.as_ref().unwrap().layers[1].content;
    // The middle moves from 960 × 540 to 540 × 960.
    assert!(
        matches!(
            headline,
            Content::Text {
                x: 540.0,
                y: 1220.0,
                ..
            }
        ),
        "{headline:?}"
    );
    let size = Size::Landscape;
    project.apply(Edit::SetSize { size }).unwrap();
    assert_eq!(project, landscape);

    let asset = "logo".into();
    project.apply(Edit::RemoveAsset { asset }).unwrap();
    assert_eq!(project.check(), Ok(()));
    let left = project.cover.unwrap();
    assert_eq!(left.frame, 45);
    assert_eq!(left.layers, cover("logo").layers[1..]);
}

fn font(digit: &str) -> Asset {
    let hash = digit.repeat(64);
    Asset {
        id: hash[..16].into(),
        name: format!("{digit}.ttf"),
        file: format!("brand-{hash}.font"),
        media: Media::Font,
    }
}

/// The demo with its title in an imported font, which the cover also uses.
fn with_font(font: &Asset) -> Project {
    let mut project = Project::demo();
    project
        .apply(Edit::AddAsset {
            asset: font.clone(),
        })
        .unwrap();
    let title = project.clips.iter_mut().find(|c| c.id == "title").unwrap();
    title.content.set_font(font.font());
    let mut layer = cover("x").layers.remove(1);
    layer.content.set_font(font.font());
    project.cover = Some(Cover {
        layers: vec![layer],
        ..Cover::default()
    });
    project
}

#[test]
fn words_stay_when_their_font_is_removed() {
    let font = font("a");
    let project = with_font(&font);
    assert_eq!(project.check(), Ok(()));
    assert_eq!(project.uses(&font.id).count(), 1);
    assert_eq!(project.used_assets().filter(|a| **a == font.id).count(), 2);

    let mut plain = project.clone();
    let asset = font.id.clone();
    plain.apply(Edit::RemoveAsset { asset }).unwrap();
    assert_eq!(plain.clips.len(), project.clips.len());
    assert_eq!(plain.clip("title").unwrap().content.font(), None);
    assert_eq!(plain.cover.unwrap().layers[0].content.font(), None);

    let mut locked = project.clone();
    let track = locked.clip("title").unwrap().track.clone();
    let track = locked.tracks.iter_mut().find(|t| t.id == track).unwrap();
    track.locked = true;
    let asset = font.id.clone();
    assert!(locked.apply(Edit::RemoveAsset { asset }).is_err());
    assert!(locked.clip("title").unwrap().content.font().is_some());
}

#[test]
fn a_scene_stays_when_its_font_is_removed() {
    let font = font("a");
    let mut project = with_font(&font);
    let clip = project.clips.iter_mut().find(|c| c.id == "title").unwrap();
    clip.content = Content::Scene {
        scene: "title".into(),
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
        from: 0,
        source_duration: None,
        props: [
            ("title_font".to_owned(), font.id.as_str().into()),
            ("words".to_owned(), "Xin chào".into()),
        ]
        .into(),
    };
    assert_eq!(project.uses(&font.id).count(), 1);
    let asset = font.id.clone();
    project.apply(Edit::RemoveAsset { asset }).unwrap();
    let (_, props) = project.clip("title").unwrap().content.scene().unwrap();
    assert_eq!(props["title_font"], "".into());
    assert_eq!(props["words"], "Xin chào".into());
}

#[test]
fn a_font_has_the_file_that_text_looks_for() {
    for file in ["a.ttf", "brand-a.font", &font("b").file] {
        let mut project = Project::demo();
        let asset = Asset {
            file: file.into(),
            ..font("a")
        };
        project.assets.push(asset.clone());
        assert_eq!(project.check(), Err(DocumentError::BadFile(file.into())));
        assert!(Project::demo().apply(Edit::AddAsset { asset }).is_err());
    }
    assert_eq!(font("a").content([1920, 1080]), None);
}

#[test]
fn agents_use_imported_fonts_but_keep_brand_fonts() {
    let (first, second) = (font("a"), font("b"));
    let mut before = with_font(&first);
    before.assets.push(second.clone());
    let set = |project: &Project, font: Option<&str>| {
        let mut next = project.clone();
        let title = next.clips.iter_mut().find(|c| c.id == "title").unwrap();
        title.content.set_font(font);
        next
    };
    for font in [second.font(), None] {
        assert_eq!(set(&before, font).review(&before), []);
    }
    let unknown = "c".repeat(64);
    assert_eq!(set(&before, Some(&unknown)).review(&before).len(), 1);
    // A font from a brand kit is in no asset.
    let branded = set(&before, Some(&unknown));
    for font in [second.font(), None] {
        assert_eq!(set(&branded, font).review(&branded).len(), 1);
    }
    // Other text may use it too.
    let mut more = set(&branded, second.font());
    let mut copy = more.clip("title").unwrap().clone();
    copy.id = "second".into();
    copy.start = more.duration;
    more.clips.push(copy);
    let mut next = more.clone();
    next.clips
        .last_mut()
        .unwrap()
        .content
        .set_font(Some(&unknown));
    assert_eq!(next.review(&more).len(), 1);
    for clip in &mut more.clips {
        if clip.id == "title" {
            clip.content.set_font(Some(&unknown));
        }
    }
    next.clone_from(&more);
    next.clips
        .last_mut()
        .unwrap()
        .content
        .set_font(Some(&unknown));
    assert_eq!(next.review(&more), []);
}

#[test]
fn a_step_with_a_refused_edit_changes_nothing() {
    let mut history = History::new(Arc::new(Project::demo()));
    let edits = [
        Edit::Remove {
            clip: "title".into(),
        },
        Edit::Remove {
            clip: "nope".into(),
        },
    ];
    let result = history.edit("remove", Author::You, edits);
    assert_eq!(result, Err(EditError::NoClip("nope".into())));
    assert_eq!(**history.project(), Project::demo());
    assert_eq!(history.next_undo(), None);
}

/// Any edit, often refused: ids come from a small set that edits add to and remove from.
fn any_edit() -> impl Strategy<Value = Edit> {
    let clip = || {
        prop::sample::select(vec!["title", "counter", "glow", "tile-3", "new-1", "new-2"])
            .prop_map(String::from)
    };
    let track =
        || prop::sample::select(vec!["titles", "shapes", "overlay", "nope"]).prop_map(String::from);
    let file = || prop::sample::select(vec!["file-1", "file-2"]).prop_map(String::from);
    let text = |text: String| Content::Text {
        style: Default::default(),
        font: None,
        x: 0.0,
        y: 0.0,
        size: 10.0,
        fill: "#fff".into(),
        text,
    };
    prop_oneof![
        "[a-z]{1,6}".prop_map(|title| Edit::Rename { title }),
        prop::sample::select(Size::ALL.to_vec()).prop_map(|size| Edit::SetSize { size }),
        (clip(), track(), 0u32..400, 0u32..200).prop_map(|(clip, track, start, duration)| {
            Edit::Place {
                clip,
                to: Placement {
                    track,
                    start,
                    duration,
                    from: 0,
                },
            }
        }),
        (clip(), 0u32..400, clip()).prop_map(|(clip, at, second)| Edit::Split { clip, at, second }),
        clip().prop_map(|clip| Edit::Remove { clip }),
        (clip(), track(), 0u32..400, 0u32..200).prop_map(move |(id, track, start, duration)| {
            Edit::Add {
                clip: Clip {
                    id,
                    track,
                    start,
                    duration,
                    label: "new".into(),
                    content: text("new".into()),
                    motion: [[0.0; 2]; 2],
                    fade: [0, 0],
                },
            }
        }),
        (clip(), "[a-z]{1,6}").prop_map(move |(clip, t)| Edit::SetContent {
            clip,
            content: text(t)
        }),
        (track(), any::<[bool; 3]>()).prop_map(|(id, [hidden, muted, locked])| Edit::SetTrack {
            track: Track {
                name: id.clone(),
                id,
                hidden,
                muted,
                locked
            },
        }),
        (track(), 0usize..5).prop_map(|(id, at)| Edit::AddTrack {
            at,
            track: Track {
                id,
                ..Track::default()
            }
        }),
        (file(), 1u32..300).prop_map(|(id, frames)| Edit::AddAsset {
            asset: Asset {
                name: id.clone(),
                file: id.clone(),
                id,
                media: Media::Audio { frames },
            }
        }),
        file().prop_map(|asset| Edit::RemoveAsset { asset }),
        (clip(), file(), 0u32..300).prop_map(|(clip, asset, from)| Edit::SetContent {
            clip,
            content: Content::Audio {
                asset,
                from,
                volume: 1.0
            },
        }),
        (clip(), any::<[u32; 2]>()).prop_map(|(clip, fade)| Edit::SetFade { clip, fade }),
        track().prop_map(|track| Edit::RemoveTrack { track }),
        file().prop_map(|asset| Edit::SetCover(Some(cover(&asset)))),
        Just(Edit::SetCover(None)),
        "[a-z]{1,6}".prop_map(|title| Edit::SetPost(Post {
            title,
            description: String::new()
        })),
    ]
}

proptest! {
    /// The timeline draws placements while a drag lasts, so none may be refused at its end.
    #[test]
    fn every_gesture_ends_in_edits_that_are_accepted(
        before in prop::collection::vec(any_edit(), 0..20),
        chosen in prop::collection::btree_set(0usize..45, 1..6),
        by in prop_oneof![-400i64..400, any::<i64>()],
        up in -5i64..5,
        ripple: bool,
    ) {
        let mut project = Project::demo();
        for edit in before {
            let _ = project.apply(edit);
        }
        let clips: BTreeSet<String> = chosen
            .iter()
            .filter_map(|i| Some(project.clips.get(*i)?.id.clone()))
            .collect();
        prop_assume!(!clips.is_empty());
        let clip = clips.first().unwrap().clone();
        let gestures = [
            Gesture::Move { clips: clips.clone(), by, up },
            Gesture::TrimStart { clip: clip.clone(), by, ripple },
            Gesture::TrimEnd { clip, by, ripple },
        ];
        for gesture in gestures {
            let mut after = project.clone();
            for edit in Project::placing(project.place(&gesture)) {
                prop_assert_eq!(after.apply(edit), Ok(()));
            }
            prop_assert_eq!(after.check(), Ok(()));
        }
    }

    #[test]
    fn undoing_everything_gives_back_the_first_document(
        steps in prop::collection::vec(prop::collection::vec(any_edit(), 1..4), 1..30),
    ) {
        let first = Arc::new(Project::demo());
        let mut history = History::new(first.clone());
        for step in steps {
            let _ = history.edit("step", Author::You, step);
            prop_assert_eq!(history.project().check(), Ok(()));
        }
        let last = history.project().clone();
        while history.undo() {}
        prop_assert_eq!(history.project(), &first);
        while history.redo() {}
        prop_assert_eq!(history.project(), &last);
    }

    #[test]
    fn a_cut_outside_the_fades_does_not_change_the_picture(at in 27u32..133) {
        let mut project = Project::demo();
        let whole = project.clips.iter().find(|c| c.id == "title").unwrap().clone();
        let cut = Edit::Split { clip: "title".into(), at, second: "title 2".into() };
        project.apply(cut).unwrap();
        for frame in whole.start..whole.start + whole.duration {
            let half = if frame < at { "title" } else { "title 2" };
            let shown: Vec<_> = project
                .visible_at(frame)
                .filter(|c| c.id.starts_with("title"))
                .collect();
            prop_assert_eq!(shown.len(), 1);
            prop_assert_eq!(&shown[0].id, half);
            prop_assert_eq!(shown[0].opacity_at(frame), whole.opacity_at(frame));
            let ([x, y], [wx, wy]) = (shown[0].offset_at(frame), whole.offset_at(frame));
            prop_assert!((x - wx).abs() < 0.01 && (y - wy).abs() < 0.01);
        }
    }

    #[test]
    fn a_placed_clip_shows_exactly_where_it_was_placed(
        clip in 0..Project::demo().clips.len(),
        track in 0..Project::demo().tracks.len(),
        start in 0u32..600,
        duration in 1u32..300,
    ) {
        let mut project = Project::demo();
        let id = project.clips[clip].id.clone();
        let track = project.tracks[track].id.clone();
        let to = Placement { track: track.clone(), start, duration, from: 0 };
        project.apply(Edit::Place { clip: id.clone(), to }).unwrap();

        let placed = project.clips.iter().find(|c| c.id == id).unwrap();
        prop_assert_eq!((&placed.track, placed.start, placed.duration), (&track, start, duration));
        if start > 0 {
            prop_assert!(!project.visible_at(start - 1).any(|c| c.id == id));
        }
        prop_assert!(project.visible_at(start).any(|c| c.id == id));
        prop_assert!(project.visible_at(start + duration - 1).any(|c| c.id == id));
        prop_assert!(!project.visible_at(start + duration).any(|c| c.id == id));
    }

    #[test]
    fn opacity_and_offset_stay_in_range(frame in 0u32..1000) {
        let project = Project::demo();
        for clip in &project.clips {
            let opacity = clip.opacity_at(frame);
            prop_assert!((0.0..=1.0).contains(&opacity), "{} at {frame}: {opacity}", clip.id);
            let [x, y] = clip.offset_at(frame);
            prop_assert!(x.is_finite() && y.is_finite());
        }
    }
}

#[test]
fn legacy_text_uses_inter_and_font_references_are_digests() {
    let mut p = Project::demo();
    p.version = 3;
    let json = serde_json::to_string(&p).unwrap();
    assert!(!json.contains("\"font\""));
    let mut loaded: Project = serde_json::from_str(&json).unwrap();
    loaded.check().unwrap();
    let Content::Text { font, .. } = &mut loaded
        .clips
        .iter_mut()
        .find(|c| c.id == "title")
        .unwrap()
        .content
    else {
        panic!()
    };
    assert!(font.is_none());
    *font = Some("../escape".to_string());
    assert!(loaded.check().is_err());
}
