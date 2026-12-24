# Emotion Studio project.json

Text clips can reference a project-local font with optional `font` (64 lowercase SHA-256 hex digits). Studio copies the file to `assets/brand-<digest>.font` when a Brand Kit review is applied. Preserve this field across edits. Omitted means bundled Inter, including legacy projects.

Optional `groups` contains arrays of two or more clip IDs. A clip can be in one group. Preserve membership across edits, keep both halves grouped on split, remove deleted members and dissolve groups with fewer than two clips.

Times are whole frames; seconds × `fps` = frames. Positions and sizes are pixels of the composition, with x to the right and y down from the top left corner. The size is one of:

| `size` | pixels |
| --- | --- |
| `16:9` | 1920 × 1080 |
| `9:16` | 1080 × 1920 |
| `1:1` | 1080 × 1080 |
| `4:5` | 1080 × 1350 |

```json
{
  "version": 5,
  "title": "Name of the project",
  "size": "16:9",
  "fps": 30,
  "duration": 150,
  "background": "#0b1020",
  "tracks": [
    { "id": "track-1", "name": "Back", "hidden": false, "muted": false, "locked": false },
    { "id": "track-2", "name": "Words", "hidden": false, "muted": false, "locked": false }
  ],
  "clips": [
    {
      "id": "clip-1",
      "track": "track-2",
      "label": "Title",
      "start": 30,
      "duration": 120,
      "content": { "Text": { "x": 960, "y": 560, "size": 120, "fill": "#ffffff", "text": "Hello" } },
      "motion": [[0, 40], [0, 0]],
      "fade": [12, 12]
    }
  ],
  "assets": [],
  "folders": {"paths": [], "members": {}},
  "cover": {
    "frame": 90,
    "hide_text": true,
    "layers": [
      {
        "id": "headline",
        "content": { "Text": { "x": 960, "y": 800, "size": 150, "fill": "#ffffff", "text": "Hello" } }
      }
    ]
  },
  "post": { "title": "Hello, in five seconds", "description": "What the video shows.\n\n#hello" }
}
```

- `tracks` go from back to front: a later track is drawn over an earlier one. Two clips on the same track must not overlap in time. Add a track when there is no room. A `locked` track belongs to the person: leave its clips alone.
- A clip shows from frame `start` for `duration` frames. `duration` of the project always becomes the end of the last clip, so you need not set it. Showing a clip earlier or later moves its `start` and keeps its `duration`, unless the person wants it on screen for longer.
- `label` is the clip's name on the timeline. Every clip needs its own `id`.
- `motion` is how far the clip is moved from its place at its start and at its end, [x, y] each, changing evenly in between. `[[0, 0], [0, 0]]` stands still.
- `fade` is the number of frames it takes to appear and to disappear, picture and sound.
- Colours are always written as `#rrggbb`.
- `version`, `fps`, `folders`, and the entries of `assets` cannot be changed.
- `cover` is the picture shown before the video plays, or `null`. It is the video at `frame`, without the video's own `Text` when `hide_text` is true, with `layers` drawn over it from back to front. Every layer needs its own `id` and stands still. Its `content` is a `Text`, `Rect`, `Glow` or `Image`. Changes to the clips at `frame` show on the cover too.
- `post` is what is posted with the video: `title`, one line, and `description`, which may have several. The `title` at the top is the project's name, not the post's.
- Keep `cover` and `post` as they are unless the person asks for a change to them.

`content` is one of these, with all its fields:

- `Text`: `x` is the middle of the line and `y` its baseline; `size` is the font size. One line only: use a clip for each line. There is one font, and the line does not wrap, so check with a still that it fits.
- `Rect`: `x`, `y` (top left corner), `width`, `height`, `radius` (of the corners), `fill`.
- `Glow`: a soft round light. `x`, `y` (its middle), `radius`, `color`.
- `FrameCounter`: prints the frame's number. `x`, `y`, `size`, `fill`.
- `Image`: `asset` (an id from `assets`), `x`, `y` (top left corner), `width`, `height`. Keep the proportions of the asset.
- `Video`: the fields of `Image`, `from` (frames of the file skipped before the first one shown) and `volume` (1 is the file's own, 0 to 2).
- `Audio`: `asset`, `from`, `volume`.

For `Video` and `Audio`, `from` + the clip's `duration` must not go past the `frames` of the asset. To cut a clip in two, the second part gets the first one's `from` plus the first one's `duration`.
