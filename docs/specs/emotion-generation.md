# Generating Media in Emotion Studio

Editors can generate from **+ → Tools**, `/tools` or Chat. The two manual tools use the same account service as the two Chat abilities. `@` selects references. Project trust still controls the existing send approval and every CLI keeps its permission checks.

Open **Plans & credits** in the sidebar, Settings or the command palette (⌘K) to see the current plan, balance and credit history. If generation stops for insufficient credits, you can visit the same page and return to your draft. Signing in loads the offer from the service. When sales are available, choose **Upgrade to Pro** or, on Pro, enter a whole USD amount and check the credit preview before choosing **Buy credits**. Review the final total on the payment page. Monthly credits expire each period and purchased credits carry over.

This L4 change affects app, AI core, library and xtask. It preserves PRJ-01, TL-01/03, MEDIA-01, CHAT-01/02/05, AI-01/02/03, ACC-01/02 and UI-01. See AI-04 through AI-08 and ACC-03/04 in [product rules](../product/rules.md).

| Plan | Observable behavior | Retained checks |
| --- | --- | --- |
| P0-03, P7-07 | During an agent turn a newly delivered asset is immediately available to the CLI. An agent undo keeps that asset. A switched project receives nothing. | `agent_tools::generated_turn`, Rune `generation-chat`, `generation-quoted`, `generation-mismatch` |
| P1-06, P7-01 | Read access, sources, quota, dates, entries and the catalog. Keep older server balances and personal history readable. No credentials on another server. | `account::simulator` with the service teams’ studio.json and media.json, Rune `generation-wallet` |
| P7-02 | A browser return from checkout does not grant credits. Keep an uncertain checkout key. A definitive refusal before checkout creation frees the purchase controls. | `checkout_is_pending_on_early_return_and_reuses_the_same_intent`, `topup_rejected_on_resume_does_not_block_a_new_purchase` |
| P7-03, P7-06 | Keyboard access, compatible options, file roles, price, refund terms, shortfall, draft and scroll access. Legacy audio providers remain independent. | Rune `generation-quote`, `generation-wide`, `generation-short`, `generation-input`, `generation-manual` |
| P6-05, P7-03 | Voiceover offers Emotion credits only when the signed-in account has access and a compatible speech model is published. Selecting the option opens an explicit price and voice review. Personal requests keep their chosen connection even after an error. | Rune `generation-speech`, `generation-no-speech`, `generation-speech-tool`, `speech_needs_an_active_source_and_uses_only_the_public_voice_and_text`, `personal_speech_never_falls_back_or_submits_twice` |
| P7-04 | Trim from an offset on the original. Source omits overlays. Preview includes the logo and captions. Sound is optional. A changed original blocks upload. | `ai::inputs::tests` checks pixels, duration, first and last frame, sound and original identity using a temporary H.264 file. |
| P7-05, P7-08 | Chat submits automatically. Retry or restart observes the existing request. Refuse an incompatible price, foreign URL, missing access, insufficient credits or exhausted quota. | `account::simulator`, `emotion_ai_core::visual`, Rune `generation-retry`, `generation-reattach` |
| P7-09 | Save verified results directly into the project so the agent can edit with the returned IDs. A targeted placement command needs an explicit request. Reject stale selection, duplicate placement, locked tracks and overlapping Preview layers. Apply full extensions from the verified source end and tails from zero. | `video_recovers_by_key_then_only_explicit_edits_use_the_frozen_source`, Rune `generation-chat` |
| P7-10 | The loopback service receives one submission for each authorized operation. Compare prices, holds, settlement, resulting Media and Timeline across Tools and Chat. | Rune `generation-balance`, `generation-retry`, `generation-chat` and the HTTP counters in `account::simulator` |

## Project Chat

Sending a request authorizes the requested image or video. Studio checks pricing in the background. The card shows progress and **Open Media** for saved results. Manual Tools keep their price review. A journal entry marked `Review` maps to `ServiceCheck` for agents. Studio checks the existing operation every 30 seconds while the project is open. A bare approval reply to that request refreshes its status locally. Status checks never send another creation request.

When a request exceeds the per-job limit, Studio requires the same explicit quantity in the message and tool call. It uses one job per image and links them to the first key. Studio checks the references and terms again after each successful import. A normal agent reply can arrive before the images. Stop, failed submission, uncertain status, changed terms, leaving the project or account and restarting discard permission to start remaining jobs. Saved images remain available. The optional batch metadata belongs to the local journal. The project and conversation formats stay unchanged.

`emotion_studio_turns` covers two reference edits, an early reply, Stop, a lost response, changed terms and a service check. Rune `emotion-images` and `emotion-servicecheck` verify the cards at both window sizes.

An imported image or video is already on disk and in the current project. The agent can use these assets immediately for an editing task, choose tracks and timing, and apply one undoable edit. For a generation-only request, Studio leaves the results in Media. Undoing an edit retains the imported assets. The montage test reads the saved project after each import and again after Undo.

## Recovery and compatibility

The managed journal sits under app storage in `managed/<account scope>/jobs/<project scope>`. Scope includes the verified account, origin, app and original project folder identity. Each record holds a UUID, intent digest, quote, phase, job ID, verified outputs and placement grants. The Chat message stores only the operation link in addition to its existing context. No token, checkout link, uploaded bytes or prompt is written to the journal.

A manual quote never uploads. Both entry points preflight, upload approved references, check the final terms and durably mark submission before the single create request. A lost reply triggers read-only lookup. Until server acknowledgment or definitive rejection the device vault holds a separate encrypted copy of the original request, including any uploaded asset IDs. Only an authenticated missing-key response enables **Send original**. That action checks the key again, requotes the same content and stops on changed terms. Neither a restart nor an agent can authorize that action. The account history retains the hold during a service check. A download or disk failure can resume via **Check status**. Verified copied files survive an interrupted registration. A checkout and a generation have separate keys. Refreshing access cannot start generation.

An authenticated 422 `invalid_asset` during recovery triggers another lookup on the same key. A late receipt takes priority. If the lookup fails, keep the encrypted request and check again. Only confirmed absence unlocks **Reattach references**. Choose local material again for each original role and review the price and refund terms. The prompt and options stay fixed. Only the priced button permits upload and submission. The app checks the key before upload and before sending. Changed terms or a stale local file stop submission. Replacing Chat material with different inputs revokes the earlier placement permission.

The library uses the content ID for deduplication and safe temporary files for concurrent imports. A running turn has a saved baseline and a live document. Rebase any earlier edits over the Media import and restart the watcher with that exact baseline. This preserves the single undo step for the agent. If the agent has changed the disk revision independently, registration waits for a safe retry.

The project document remains v5. Older chat messages still decode. Refresh an old timeline pin before using it for generation. There is no variable playback-rate field in this document format. The input renderer follows the existing frame timing, trim, position and motion. The placement command requires a single English or Vietnamese edit instruction outside quoted material. It checks any named object against the imported Media type and leaves conditional, negated or ambiguous requests in Media. An explicit timestamp binds insertion to the corresponding project frame. A playhead instruction uses the frame at send time. Before the CLI writes, Studio stores the expected project revisions before and after the edit. An unchanged document allows the same placement again. The resulting revision consumes the grant even if the confirmation was lost. Any unrelated revision requires inspection.

## Verification boundary

Run `cargo xtask verify --base <starting revision> --plan` and then the same command without `--plan`. [Rune scenarios](../../tests/ui/README.md) produce screenshots and element trees in `out/verification/ui`. The simulated session exercises the real Rust HTTP reader. Native screens are assessed from Rune output. Hallmark’s browser linter has no Rust renderer.

### Opt-in local Worker checks

Use a fresh development database, storage and registry with the service's API on `http://localhost:9487` and the development email flow. Publish only the simulated provider and test models. Keep real payments, external providers and production credentials disabled. Build with `cargo test -p emotion-studio --no-run` before changing the test home. Run the emitted test binary directly in a subshell, once per disposable identity.

```sh
unset EMOTION_STUDIO_AI_FIXTURE
export HOME="$(mktemp -d)" EMOTION_STUDIO_API=http://localhost:9487
export RUNE_PREFS_DIR="$HOME/prefs" EMOTION_STUDIO_LIBRARY="$HOME/projects"
export EMOTION_STUDIO_JOINED_TEST="$HOME" EMOTION_STUDIO_TEST_USER=desktop-pro
touch "$HOME/isolated-worker-test"
"$TEST_BINARY" --ignored --exact account::joined::device_and_wallet --nocapture
```

The test completes OTP and device approval, revokes the browser session, restores the desktop session and checks both credit endpoints. In the same environment the debug Rune app can reopen the session. Preserve that home across restarts. Only grant the resulting local test user credits through the development admin API.

- `outside_pilot` checks a disposable user outside the selected audience. Expect an empty catalog, a denied quote and an unchanged ledger before enabling that user.
- `interrupt_with_reference` renders a Demo frame and stops before the create call. Expire only the test upload in isolated development storage. Check that **Send original** leads to reattachment, then confirm a fresh price and compare the original key, one hold, one settlement and one delivered result.
- `placement_after_reopen` checks the results after running the two denied scene prompts and one explicit video placement from [the test agent](../../tests/ui/generation.sh). Undo once and quit the app before the check. Both denied clips must remain absent, and the used placement must stay consumed.
- `interrupt_before_post` stops immediately after the durable intent on a funded account. Reopen the app twice, compare the unchanged ledger, confirm **Send original** once and check for one Media item and one settlement.
- `replay_after_reopen` requires a separate account with a single Chat video from [the test agent](../../tests/ui/generation.sh), a 320,000 credit quote and a 75% refund policy. Republish with changed terms before replay. The same key must find the first job and reject changed content.
- `private_inputs_and_owner_only_download` needs an owner with an image result and a second disposable Pro user named `desktop-exact`. Set up 320,000 credit video edits, 20,000 credit image edits and a catalog without sound input.

Delete the disposable homes and service state after verification. Local simulation cannot establish real Polar payment, external provider quality or live service readiness.
