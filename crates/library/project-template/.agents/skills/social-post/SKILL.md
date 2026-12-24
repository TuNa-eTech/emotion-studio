---
name: social-post
description: >-
  Make the cover of an Emotion Studio video and write the title and description it is posted with.
  Use for covers, thumbnails, post titles, descriptions and hashtags for YouTube, TikTok,
  Instagram and other networks.
---

# Covers and posts

The cover and the post are the `cover` and `post` fields of `project.json`. `studio schema` tells
what is in them. Do what was asked: a request for a title is not a request for a cover.

Change only `cover` and `post`. Leave clips, tracks, assets and the project's own `title` alone,
even if a clip would look better on the cover elsewhere. Say so instead.

## 1. Know the video first

- Read the text clips and captions in `project.json`, and the request, the pins and attached files.
- Look at the video: `studio still` with 6 to 12 frames spread over it.
- Find the one thing a viewer gets from it, and who that viewer is.

Write in the language of the video unless the person asks for another. Take names, numbers, prices
and claims from the video or the person. Never invent them, nor links, handles or quotes. Ask when
the post needs a fact that is missing, or leave it out and say so.

## 2. The cover

It is seen small, between others, for less than a second. One picture, one idea.

1. Pick `frame`: a sharp picture with one clear subject, a face or the result, and calm space for
   words. Avoid fades, cuts and motion. The first frame is often empty.
2. Set `hide_text` to true when the video's own text would compete with the headline.
3. Add `layers`, from back to front. Usually a headline and at most one shape or logo.

The headline:

- Two to five words that add to the picture. It need not repeat the title of the post.
- A `Text` layer is one line and does not wrap. Use a layer for each line, with `y` about 1.15 ×
  `size` apart.
- `size` from 1/12 to 1/7 of the width of a landscape video, 1/9 to 1/6 of an upright one. A line is
  roughly 0.55 × `size` × its letters wide. Keep it within 85% of the picture.
- Strong contrast. On a busy frame put a `Rect` behind the words. Colours have no transparency, so
  a shape hides what is below it. Keep it off faces.

Keep words and faces out of the outer 10%. Networks put the length of the video in the bottom right
corner, buttons over the right and bottom of upright videos, and crop covers in profile grids. In an
upright video keep the headline near the middle.

Use an attached Brand Kit, its colours, logo and `font`. `Image` layers take an id from `assets`.
Keep the proportions of the file.

Then run `studio check` and `studio cover`, and open the picture it prints. Judge it as if it were
as wide as a thumb: can the words be read, is the subject clear, is anything cut off or covered?
Correct and look again.

## 3. The post

One `title` and one `description` for all networks. YouTube has a field for each. TikTok and
Instagram get both as one text, the title first.

- `title`: one line that says what the viewer gets, the important words first. Aim for 40 to 70
  characters, as the end is often cut off. No clickbait the video does not keep.
- `description`: the first two lines matter, as the rest is folded. Then what is in the video, in
  short paragraphs, then any links and credits the person gave, then 3 to 5 hashtags that fit.
- Write as the person would. Use emoji, capitals and calls to action only if that is their style.

`studio check` counts it against what the networks take. Shorten what is over a limit, unless the
person only posts where it fits.

## 4. Edit and report

- Start from what is there. If the person has written a title or placed layers, change only what
  was asked. Offer other versions in the chat, not in the file.
- Give every layer an id of its own and keep the ids of those that stay.
- Tell in a sentence or two what the cover shows and what the post says. The Cover tab saves the
  picture and the Post tab copies the words. You cannot post anything.
