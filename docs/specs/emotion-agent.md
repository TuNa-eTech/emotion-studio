# Emotion in Chat

A person without a local agent can sign in, select Emotion and ask Studio to edit
the open project. Project chat also supports Claude Code, Codex and Antigravity.
Creative DNA and Brand chat offer Emotion, Claude and Codex. Personal agents keep their
own models, permissions and accounts. A failure never changes the selection.

Risk **L4** covers project files, private context, account access and charges.
The boundaries are app, agent, harness, project, library, scenes, render and
the account service. See [EMO-01 through EMO-11](../product/rules.md), CHAT-01,
CHAT-05 and AI-07.

| Given | When | Observable outcome | Test or evidence |
| --- | --- | --- | --- |
| Pro with sufficient credits | One message changes several clips | Preview shows checked versions and one Undo restores the original | `emotion_studio_turns` compares the entire project after Undo. Rune `emotion-ability` adds three clips and `emotion-abilityundo` compares every saved clip with the original after one Undo at both sizes. The local Worker test `acceptance::project` checks Undo and billing. |
| Trial with one message left | DNA and Brand send together | One succeeds and the other keeps its draft with a quota notice | `emotion_studio_turns` starts DNA and Brand against a simulator with one message left. `acceptance::trial` checks the same race against the local Worker and verifies the quota. Rune `emotion-dnaspent`, `emotion-brandspent` and `emotion-spent` cover all three chats. |
| Free without granted credits or a paused model | The person selects Emotion | Studio explains the unavailable option and leaves personal agents alone | Rune `emotion-free`, `emotion-paused` and `emotion-disabled` at both sizes |
| A scene still fails after two repairs | The turn ends | The last working version stays open and the answer identifies unfinished work | `repair_or_discard`, `broken_scene_never_written`, `emotion_studio_turns` |
| Stop, lost stream or restart | A call may have cost credits | Studio offers Continue, shows the charge after settlement and releases the hold without repeating the call | `emotion_stop_closes_comment_stream`, `emotion_dropped_connection_never_replays`, `emotion_closing_settles`, `final_history_failure_preserves_answer`. `emotion_crash_boundaries` relaunches at 12 boundaries, `emotion_studio_turns` covers uncertain openings and Continue with missing or damaged history, and `continue_repairs_tool_pairs_without_replaying_them` covers intervening edits. Rune `emotion-stop`, `emotion-lost`, `emotion-restart` and `emotion-continued` run at both sizes. |
| One conversation uses an unknown agent | Another receives messages and is saved twice | The unreadable conversation keeps its position and contents | `future_chat_survives_messages_and_repeated_saves` |
| Truncated chat file | The first replacement is saved | The previous bytes survive in the project cache | `future_chat_truncated_file_has_a_recovery_copy` |

## One message and one charge

Pro, Trial and accounts with granted credits can use Emotion. Trial shares
one monthly message quota across project, DNA and Brand chat. After that
quota is used, messages can still draw on granted credits. The project model picker shows the public name and supported
efforts. The first Emotion send still requires consent to data sharing and credit use.
**Always allow** in the project Chat header and **Settings → Chat agents** skips
ordinary send confirmations for the selected agent. It defaults on for each
verified folder on this device and keeps any previous **Trust this project** choice.
Turning it off returns queued messages for review and leaves the running turn alone.
**Allow once** sends one turn. **Always allow** on the confirmation sends the turn
and restores direct sends. CLI permission checks still apply. Each action request
starts with a short question. **Show details** reveals the command or file path
without answering. **Allow once** approves only that action. Sign-in, upgrade,
exhausted quota and temporary unavailability have separate explanations.

All four agents share the same send preference. Studio verifies the folder
identity for each dispatch, one-time approval, retry and repair. If the
folder changed, stop the turn and keep unsent requests in memory. A local
record binds a CLI session to the device, project folder and agent. A
copied or older conversation without a matching record starts a fresh CLI
session with the usual conversation recap. This never retries a paid turn.

After dispatch, the agent handles routine work in the open project. Emotion
uses checked editor operations. Claude uses restricted `acceptEdits` with
working-directory checks and requires its native shell sandbox. Codex uses a
named permission profile that restricts access to the project and private
helper, with no network for commands and no privilege escalation. Antigravity
uses `accept-edits` and `proceed-in-sandbox` in a private server, with
non-workspace access off. CLI support and administrator policies still apply.
These scopes cover the agent's work. The CLIs themselves need their own
runtime, account state, temporary storage and provider connections.

Original assets, annotations, chat, recovery files and Studio configuration
stay protected. Studio mediates template access and publication so the CLI
does not need direct access to shared template storage. Separate working
files are outside timeline Undo. Brand and DNA writing sessions remain
tool-free. Settings shows setup commands on request.

One message opens one turn with a stable request key. The service reserves the
lesser of the model ceiling and the available balance, plus one Trial message
where applicable. Below a fifth of the ceiling it refuses and reports the
shortfall. Each model call must fit the remaining hold even at maximum output.
The service totals actual input, cached input and output usage, rounds up once
and settles once within the hold. In project Chat, hover over the duration to see
the settled charge, including zero. Estimates are marked when counts are missing. A failed writing answer still shows its charge beside the error while the draft stays editable. A refused opening has no charge. An unbilled turn restores
the Trial message. Separate media jobs retain their approval and billing rules.

## What runs on the computer

The harness runs on a worker thread. It owns context, the call loop, tools and
a local journal. Its Model interface uses a single stream format through the
app's account client. Host provides rendering, scene compilation and editor
operations. Keeping this loop here fits ordinary threads and `ureq`, keeps the
sign-in token inside `account/cloud.rs` and avoids bringing in about 89,000
lines of async `opencode-ai` code for provider differences the service handles.

Project chat has no shell. It can inspect and edit by ID with `read_project`
and `edit_project`, read and compile scene changes with `read_scene` and
`edit_scene`, inspect up to twelve frames or a close-up with `look`, consult
`guide` and `ask_user`. Existing editing and generation permissions apply to
`run_tool` and `generate`. `analyze_media` inspects source material. DNA and
Brand turns have no tools and return suggestions for review within the
approved scope. Each starts fresh in a temporary folder. The service receives
the respective writing rules and the approved text, including its selected
context, without project history or images. An incomplete answer or an
unexpected tool request fails the message and keeps the draft. Library
transcripts can store a charge with each answer. Brand chat beside the editor
includes the target scope, selection count, playhead, range, aspect and frame
rate and has no saved transcript.

For calculations and patterned edits, `script` runs a JavaScript function
body in a fresh QuickJS runtime. It receives the draft as `project` without
scene source. Returning `{edits: [...]}` applies one atomic `edit_project`
list. Other return values and bounded console output come back as text.
There are no host functions, module loader, files or network. Stop interrupts
execution. Limits are 500 ms, 64 MiB of runtime memory, a 128 KiB stack,
64 KiB of code, 4 MiB of project data, 512 KiB of serialized output and
4 KiB of logs. Windows omits the dependency, tool and instructions pending
a successful native build there.

Each change stays in memory until project review and any scene compilation
succeed. Respect locks and merge newly delivered media before saving. Only
checked versions reach the open project through the library. The watcher
groups them into one history step. Check and save once per answer, and also
before an explicit `look` following edits. A failed check leaves `look` on
the last good version. Allow two final repair attempts for an invalid draft,
then discard it and explain what remains.

For vision models, saved visual changes can bring up to three reduced-size
pictures of affected clips and cuts or the cover. Skip automatic previews
when the answer includes `look`, for invisible or audio-only changes and
after two batches or about three seconds of drawing per message. Failed
pictures are omitted. Default limits are
40 calls, 15 minutes and 24 KB per tool result. Warn on three identical actions
and stop continued repetition. Ask for a short conclusion near the limit.

## Privacy

Before first use explain that the service forwards messages, instructions,
tool definitions and results, relevant project details and selected pictures
to a third party. Capture selection and playhead at send time. Keep history
under `.cache/emotion/` locally. Retain the latest exchange in full without
pictures, plus the last saved document and its scene sources. On the next
message, report intervening editor changes and affected scene names in up
to 2 KiB. Earlier turns contain only the person's words, the final answer
and up to 2 KiB of saved changes each. Build these records locally. Drop the
oldest whole turns with an omission count beyond 60 KiB or 15% of context,
whichever is smaller, estimating three UTF-8 bytes per token.

Above 70% reported context use, replace older tool results in one batch
toward 45%, retaining the newest six and every assistant message. The
one-time context overflow recovery still applies. Rebuild missing, obsolete
or broken sessions from the visible conversation before opening another
turn. The service neither stores nor logs content.
Operational records contain identifiers, counts, times and error codes.
Responses use `no-store`. Provider identity, real model names, keys and cost
prices stay on the service.

## Recovery and compatibility

Stop interrupts waits and closes the stream so the service cancels generation
and accounts for partial use. Expect data or a comment every five seconds.
Thirty seconds of silence or EOF without a terminal event means a lost stream.
Use the complete final message including unknown fields for subsequent calls.

Look up a lost call by its key. Poll a running call every two seconds for up
to forty seconds. Only a confirmed missing call can be resent with the same
key. A confirmed unbilled failure permits up to two retries with new keys,
using the requested delay or one and four seconds. Shorten context once for
a context overflow. A billed, completed or uncertain call ends recovery at
the last good version. The service cannot return lost answer content.
Project chat offers Continue. A person must approve every new paid turn.

Send idempotent finish on completion, failure or Stop as soon as possible.
If a call is still closing, the last closer settles and releases the hold.
After restart use the journal to finish interrupted work. Only project
chat offers Continue. A missing conversation still releases its hold.
A definite opening refusal clears the record. Temporary failures retry after
10, 30 and 60 seconds, then every five minutes.
Abandoned holds expire after sixty minutes of inactivity.

In `chat.json` keep each unreadable conversation as JSON in its original slot.
List the readable ones with one quiet count of the rest. Open the newest
readable conversation if necessary, or start an empty one. Before replacing
a broken file, preserve it as `.cache/chat.json.bak`. A failed backup blocks
replacement. DNA and Brand leave unreadable transcripts alone. Unknown agent
preferences fall back to the default while known models and access survive.

## Review

The desktop tests use the loopback account simulator. The [free acceptance run](../emotion-measure.md#local-acceptance) uses the local API and CMS with a simulated connection. It checks project edits, text-only chats, Stop, restart, duplicate openings, Trial quota and a pause during a turn against the ledger. Rune scenarios have `-small` (860 × 560) and `-large` (1280 × 720) suffixes. The opt-in `account::joined::emotion_message_ledger` check uses the isolated Worker setup in [Emotion generation](emotion-generation.md#opt-in-local-worker-checks) with the development simulated model.
Free access, subagents, MCP, a separate planning mode and automatic spending
of Emotion credits on voiceover are out of scope. Voiceover still needs
explicit quote approval. The free checks establish behavior and accounting. Paid comparison and blind evaluation remain open.
