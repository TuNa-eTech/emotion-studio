# Generating Media in Emotion Studio

Editors can generate from **+ → Tools**, `/tools` or Chat. The two manual tools use the same account service as the two Chat abilities. `@` selects references. Project trust still controls the existing send approval and every CLI keeps its permission checks.

This L4 change affects app, AI core, library and xtask. It preserves PRJ-01, TL-01/03, MEDIA-01, CHAT-01/02/05, AI-01/02/03, ACC-01/02 and UI-01. See AI-04 through AI-06 and ACC-03 in [product rules](../product/rules.md).

| Plan | Observable behavior | Retained checks |
| --- | --- | --- |
| P0-03, P7-07 | During an agent turn a newly delivered asset is immediately available to the CLI. An agent undo keeps that asset. A switched project receives nothing. | `agent_tools::generated_turn`, Rune `generation-chat` |
| P1-06, P7-01 | Read access, sources, quota, dates, entries and the catalog. Keep older server balances and personal history readable. No credentials on another server. | `account::simulator` with the service teams’ studio.json and media.json, Rune `generation-wallet` |
| P7-02 | A Polar browser return does not grant credits. Retry an uncertain checkout only with its original key. | `checkout_is_pending_on_early_return_and_reuses_the_same_intent` |
| P7-03, P7-06 | Keyboard access, compatible options, file roles, price, refund terms, shortfall, draft and scroll access. Legacy audio providers remain independent. | Rune `generation-quote`, `generation-wide`, `generation-short`, `generation-input`, `generation-manual` |
| P7-04 | Trim from an offset on the original. Source omits overlays. Preview includes the logo and captions. Sound is optional. A changed original blocks upload. | `ai::inputs::tests` checks pixels, duration, first and last frame, sound and original identity using a temporary H.264 file. |
| P7-05, P7-08 | Chat submits automatically. Retry or restart observes the existing request. Refuse an incompatible price, foreign URL, missing access, insufficient credits or exhausted quota. | `account::simulator`, `emotion_ai_core::visual`, Rune `generation-retry` |
| P7-09 | Only an explicit placement request can consume a generated ID. Reject stale selection, duplicate placement, locked tracks and overlapping Preview layers. Apply full extensions from the verified source end and tails from zero. | `video_recovers_by_key_then_only_explicit_edits_use_the_frozen_source`, Rune `generation-chat` |
| P7-10 | The loopback service receives one submission for each authorized operation. Compare prices, holds, settlement, resulting Media and Timeline across Tools and Chat. | Rune `generation-balance`, `generation-retry`, `generation-chat` and the HTTP counters in `account::simulator` |

## Recovery and compatibility

The managed journal sits under app storage in `managed/<account scope>/jobs/<project scope>`. Scope includes the verified account, origin, app and original project folder identity. Each record holds a UUID, intent digest, quote, phase, job ID, verified outputs and placement grants. The Chat message stores only the operation link in addition to its existing context. No token, checkout link, uploaded bytes or prompt is written to the journal.

A manual quote never uploads. Both entry points preflight, upload approved references, check the final terms and durably mark submission before the single create request. A lost reply triggers read-only lookup. Review leaves the hold visible. A download or disk failure can resume via **Check status**. Verified copied files survive an interrupted registration. A checkout and a generation have separate keys. Refreshing access cannot start generation.

The library uses the content ID for deduplication and safe temporary files for concurrent imports. A running turn has a saved baseline and a live document. Rebase any earlier edits over the Media import and restart the watcher with that exact baseline. This preserves the single undo step for the agent. If the agent has changed the disk revision independently, registration waits for a safe retry.

The project document remains v5. Older chat messages still decode. Refresh an old timeline pin before using it for generation. There is no variable playback-rate field in this document format. The input renderer follows the existing frame timing, trim, position and motion. The placement command recognizes explicit English and Vietnamese verbs and leaves ambiguous requests in Media. A placement grant is consumed before writing, so a lost write acknowledgment requires inspection.

## Verification boundary

Run `cargo xtask verify --base <starting revision> --plan` and then the same command without `--plan`. [Rune scenarios](../../tests/ui/README.md) produce screenshots and element trees in `out/verification/ui`. The simulated session exercises the real Rust HTTP reader. Native screens are assessed from Rune output. Hallmark’s browser linter has no Rust renderer.

The simulator does not prove a production charge, a real Polar payment, external provider quality or the integrated worker ledger. Repeat the purchase, quota, restart and reconciliation checks with the joined service and a sandbox account before activation. Keep production generation and paid retries disabled during verification.
