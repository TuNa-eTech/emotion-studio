# Rune UI checks

Run `cargo xtask verify --ui` from the workspace on a macOS development machine with the normal app build dependencies. The runner builds the debug app once and launches a fresh process with a temporary home, preferences and project library per case. It uses the Demo project. The agent scenarios use private copies of the offline [Editor](dna-agent.sh), [DNA Chat](dna-chat.sh), [Brand Chat](brand-chat.sh) [Chat replies](chat-reply.sh), [Video template](template.sh) and [generation](generation.sh) CLI stubs. Generation cases use a loopback HTTP simulator and a temporary session. The debug fixture is limited to scripted Rune runs. Each case times out after 60 seconds. Avoid simultaneous runs in one checkout because they write the same evidence paths.

Review `out/verification/ui/<case>/` for the Rune script, stderr log, final element tree and screenshot. A failed image comparison also saves a white-on-black difference mask. A scenario that fails before its screenshot may only have a log and script.

| Cases | Assertions |
| --- | --- |
| brand-form, brand-command-menu, brand-remove | At 860 × 560, verify grouped fields and focus, pick a local action in Chat, cancel and confirm item removal while preserving the published version. |
| brand-recovery, brand-variant | At 860 × 560, open /brand, request deletion in kit chat, confirm, restore and compare a version. Create a linked variant and check for updates. |
| brand-update, brand-sources | Resolve a color conflict, retain a custom role and publish from kit chat. Open /sources and type a URL without fetching. |
| brand-author, brand-exception | At 860 × 560, enter a custom style and publish it or persist a clip exception and reopen Review. |
| desktop, narrow | Panel and composer controls fit and do not overlap their neighbours. Always allow is focusable. Sidebar collapses at 1024 × 650. |
| scroll | Scroll the abilities list on a narrow window. The last of thirteen items must fit inside the popup. |
| billing-signed-out, billing-free, billing-keyboard | Open Plans & credits from the sidebar or via ⌘K at 860 × 560. Signed-out users see Sign in. A signed-in Free user sees the published Pro offer and upgrade action. |
| billing-sandbox | Use a simulated Free account at 860 × 560. Check the test-card warning and upgrade action. Ordinary sessions must never show the sandbox warning. |
| billing-pro, billing-custom, billing-invalid | Open the page from the account menu at 1280 × 720. Check the preset USD amount and credit preview, then replace the amount from the sidebar at 860 × 560. Verify focus, the preview for $7 and a disabled action above the $100 fixture limit. No checkout opens. |
| generation-wallet, generation-balance, generation-recharge | At 860 × 560, visit Plans & credits from Settings while sales are closed. After importing an image, scroll to the wallet history and check the balance, hold and settlement. Follow the insufficient-credit action from Tools to the same billing page. |
| generation-quote, generation-wide, generation-short | Open Tools from the keyboard, verify prompt focus and a pinned price and refund policy at 860 × 560 and 1280 × 720. Follow the shortfall link to billing and return to the editor with the prompt and shortfall intact. |
| generation-input, generation-manual | Pin a Preview frame via `@`, select its role and check file preview access. Double-click Generate, then scroll to the single saved result. |
| emotion-images, emotion-servicecheck | At 860 × 560 and 1280 × 720, check the saved count and Open Media or automatic status tracking. Scroll the conversation in the small window. No inline prices, approval or retry action during tracking. |
| generation-chat, generation-retry | Use real CLI calls from a disposable agent. Omit the optional duration and use the same published default as Tools. Recover a lost video submission and wait beyond the IPC timeout, make the disposable project briefly read-only, restore permissions, retry the failed insert at 12 seconds, reject duplicate placement and undo. Retry a failed agent turn with the same operation and require a request for any timeline edit. |
| generation-quoted, generation-mismatch | Submit through Chat. Refuse an insertion inferred from quoted sign text or a request for audio when the actual result is a video. Verify the imported project stays unchanged. |
| generation-reattach | Pin a Preview frame, interrupt submission and expire the upload. Reattach a frame after confirmed absence, confirm the new quote and check one Media result. |
| generation-recover, generation-failed | Inspect explicit recovery for a missing POST and verify that terminal success and failure offer New request. |
| generation-no-speech, generation-speech, generation-speech-tool | Check the Voiceover source from the Chat ability and Tools. Require verified availability, explicit selection, prompt focus and a priced action before spending. |
| template-home-small, template-empty-small, template-list-small, template-details-small | At 860 × 560, reach the templates from Home and the sidebar, whose last place stays on screen. Check the empty list, a saved template with its slots, the old Brand kit by name and an older version. |
| template-form-small, template-files-small | Fill a template with eight slots. Scroll to the last and type in it. Empty fields are not shown as errors. A dropped picture goes to the first slot that takes one. Create project stays off until nothing is missing. |
| template-review-small, template-save-small | Save the Demo project as a template from the command palette or the page. Nothing is on disk before Save, which the space bar presses. |
| template-agent-small, template-proposal-small | A disposable agent proposes a template with the real `studio template` commands while Always allow is on. Chat offers Review, and nothing is saved. The review shows the agent's name for it. |
| home, search | Opening the page or command palette focuses its input. |
| dna-style, dna-pin | Find Bếp using `@Bep`, supply the matching dish and use a rule once at 860 × 560 or pin its version for the project. |
| dna-author, dna-sources, dna-proposal | At 860 × 560, publish a multilingual group with a conditional rule, select a project observation and accept it, or approve one simulated proposal in a disposable folder. |
| dna-cancel, dna-duplicate, dna-manage, dna-delete | Cancel creation and duplication without leaving profiles. Publish one copy, edit details, archive, restore, cancel deletion and confirm permanent deletion at 860 × 560. |
| dna-rules, dna-briefs | Rename a group, edit priority and review removals. Edit, run and remove a saved case without losing another brief being typed. Read versions back from disk. |
| dna-notes, dna-scroll, dna-starter | Add and edit observations, cancel then confirm removal, scroll to learning controls and prefill a focused Chat message without sending. |
| dna-variants | Compare a base and two variants against three saved cases at 860 × 560. Each version matches a different case. |
| dna-lesson | Enable suggestions, pin the style, change aspect ratio and verify the suggestion stays separate from the draft and published version. |
| dna-agent | Send an offline edit, undo it, check the original project and verify the next turn starts without the previous style or session. |
| chat-setup-small, chat-setup-details-small | An unavailable agent shows its status. Expand Setup instructions by keyboard to see and copy the command. |
| chat-permissions-small, chat-confirm-once-small | At 860 × 560, focus the single Always allow switch in Chat agents. Turn it off with Enter, scroll back to Chat and approve one send. Verify the stub receives `acceptEdits` and the separate action prompt stays reachable. |
| chat-allow-small | At 860 × 560, turn off Always allow. Choose Always allow when sending, then send a second message directly. Check both requests reach the stub once and expand the full file path without answering the agent's permission request. |
| chat-permission-small, chat-permissionreply-small | Send with Always allow on by default. Verify the stub receives `acceptEdits`. Deliver a permission request and a choice together through the offline CLI stub. Show the file name and both buttons with the full path folded. Decline, select Blue and verify the two independent replies. |
| chat-permission-command-small, chat-permission-details-small, chat-permission-next-small | Keep the command hidden in the pending step and prompt. Open details to read the exact command at 860 × 560 with both actions still accessible. Allow once answers only that request. The next request starts folded. No command runs. |
| emotion-notice-small, emotion-notice-large | Show the first-send data sharing and credit notice above a long request, within the visible review area at both sizes. |
| emotion-choices, emotion-choose, emotion-showreview | Scroll to the last of ten options, select it, confirm with Done and answer the following question. Open a pending export and verify the action is reachable without executing it. |
| chat-copy | Select a paragraph of an answer, copy it with ⌘C while the timeline has clips, and paste it into the message. |
| chat-reply | At 860 × 560, check Always allow fits beside history, new conversation and collapse. Code is folded, wording stays in sight with its own copy button, and Show goes to the changed clip. |
| chat-retry | At 860 × 560, focus Always allow, turn it off with Enter and choose Allow once. Verify Claude still receives `acceptEdits`. Retry a failed turn that may have been billed. Studio asks first, then waits for a fresh send approval. |
| brand-proposal | Approve a simulated text-only chat request, exclude one suggested style, publish the other and apply it to two text clips without changing position, text or timing. |
| brand-preview | Find Mây Coffee using `@May Coffee`, review the full project and request before and after frames at 860 × 560. |
| brand-audit, brand-undo | Pin a version, confirm a second check finds two matches and offers no fixes. Separately verify one undo restores both styles and enables redo. |
| settings, typing | Settings navigation is reachable. Typing `voice` keeps focus and shows results. |
| update-ready, update-downloading, update-failed, update-current | At 860 × 560, follow the title bar notice to About, search for updates by keyboard and reach Cancel during a download. Check the progress bar, restart action, release notes, automatic downloads and retry after failure. Scripted snapshots use local fixtures without contacting the release service or launching an installer. |
| sign-in-offline | With no server to reach, signing in says why it failed and can be tried again. |
| chat, reference, workflow, escape | Start suggestions using the three shortcuts. Escape dismisses abilities while keeping the draft and focus. |
| catalog, focus | Catalog offers an insertion action. Focus mode retains Chat and Preview and hides Media and Timeline. |
| chat-files, chat-files-refused, chat-files-document, chat-files-archive, chat-files-font, chat-files-focus | Drop a picture, a document or an archive on Chat: it is in the project and attached to the message, not on the timeline. A hidden file is refused with the reason in Chat. A font dropped on the preview is imported and used by the selected text. In focus mode a picture dropped on the preview becomes a clip. |
| font-list-small, font-offline-small, font-text-small | At 860 × 560, search Google Fonts from the Media plus button and mark a family with the arrow keys. Without an answer from Google the list stays open and says why. By keyboard alone, the selected title takes a font that was not in the project. Answers come from a folder in the test's home, never from the network. |
| font-style-small | At 860 × 560, the keyboard alone gives the selected title an outline, more line spacing and lines that wrap. The panel stays in the window, and only that title is saved with a style. |
| forward, keyboard | The button and period shortcut each move forward one frame. |
| post, post-undo | At 860 × 560, type a title and a description with every clip selected. ⌘D and ⌘G stay away from the timeline, the button says "Copied", and undo takes back only the description. Redo is then enabled in the timeline actions menu, as the toolbar has no room for its button at this size. |
| cover, cover-delete | At 860 × 560, add a line of text to the cover, hide the video's text and go one frame on. Delete removes the layer and leaves the clips alone. |
| cover-save | Save the cover as a JPEG in the test's own folder, with nothing else left there. |
| post-ask | The Post tab's chat button adds the ability to the message and puts the cursor there. Nothing is sent. |
| cover-tab, video-tab | The tools of the video leave with it, and picking one brings the video back. |
| export | The dialog is on screen with focus on its close action. |

To check just the chat approval flow with a freshly built debug app, run `EMOTION_CASES=allow,confirm-once,permission,setup,retry,reply,notice cargo test -p xtask emotion_chat_windows -- --ignored`.

The same test takes the names of the template scenarios, for example `EMOTION_CASES=home,list,details,form,files,review,save,agent,proposal`. A whole scenario name works too, for example `EMOTION_CASES=desktop,narrow,catalog`.

The four PNGs here are macOS reference images captured with Rune at scale 1. For desktop, narrow, chat and typing, a pixel counts as changed if any RGBA channel differs by more than 32. More than 1% changed pixels fails the scenario. This catches broad changes while allowing small rasterization differences. The tree checks cover specific controls that may be smaller than this threshold.

For an intentional visual change, inspect the actual screenshot alongside the previous reference and the difference mask. Copy only the reviewed image to its matching path, for example `cp out/verification/ui/chat/actual.png tests/ui/chat.png`, and rerun the suite. Never refresh baselines automatically in CI. For additional cases, extend `CASES` and the corresponding assertion in `xtask/src/ui_verify.rs` using keys from the Rune tree. Studio saves half a second after the last change, so put `wait-save` after the last edit when the case checks the saved project.
