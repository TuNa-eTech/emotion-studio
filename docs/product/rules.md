# Product rules and regression evidence

Use these identifiers in acceptance examples and reviews. The last column names a
test or a Rune scenario. Run the [shared verification workflow](../verification.md)
for the applicable crates. Add a failing example before changing an established rule.

| ID | Invariant | Evidence |
| --- | --- | --- |
| TL-01 | A locked track rejects clip edits. A rejected step leaves the document unchanged. | `a_locked_track_refuses_edits_to_its_clips`, `a_step_with_a_refused_edit_changes_nothing` |
| TL-02 | Trim retains at least one frame and stays within source bounds. | `trimming_keeps_one_frame_and_ripple_takes_the_rest_along`, `a_trim_stops_where_the_file_does` |
| TL-03 | Undo restores the original document. A cut outside fades preserves the picture. | `undoing_everything_gives_back_the_first_document`, `a_cut_outside_the_fades_does_not_change_the_picture` |
| PRJ-01 | Save order is preserved. Supported legacy fixtures must reopen with the same project state. | `finishing_writes_every_save_in_order`, `golden_motion_and_sync` |
| PUB-01 | A cover and a post are saved, copied and undone with the project. Older projects open without them. Neither changes the timeline or the project's title. | `a_cover_and_a_post_are_set_undone_and_leave_the_video_alone`, `older_documents_open_without_a_cover_and_copies_keep_theirs` |
| PUB-02 | A cover that cannot be drawn is refused whole. Agent mistakes name the layer. A shorter video keeps the chosen frame. | `a_cover_that_cannot_be_drawn_is_refused_whole`, `a_cover_and_a_post_may_be_written_and_mistakes_name_their_layer`, `a_shorter_video_does_not_blame_its_cover` |
| PUB-03 | What is typed in the post is saved like any edit. Typing in one field is one undo step, never merged with another change. Keys typed there stay away from the timeline, and nothing can be typed while an agent works. | `letters_typed_in_one_go_are_one_step`, `another_edit_while_typing_keeps_its_own_step`, Rune `post`, `post-undo` |
| PUB-04 | Limits are shown and never cut the words. They count what would be pasted. | `limits_count_what_would_be_pasted`, `only_what_is_past_a_limit_is_over_it` |
| PUB-05 | The cover is drawn and edited like the video, with the video's clips below the layers and out of reach. Working on it never changes a clip or moves the timeline's playhead. | `a_scene_draws_the_layers_over_the_video_and_keeps_it_out_of_reach`, `layers_come_back_from_a_scene_as_they_were_changed_there`, Rune `cover`, `cover-delete` |
| PUB-06 | A file used only on the cover counts as used, and deleting it is confirmed. | `deleting_files_says_what_goes_with_them`, `skips_broken_projects_and_prefers_unsaved_local_edits` |
| PUB-07 | The cover is saved as a JPEG or PNG in the size of the video, from the original files. It replaces a file only once it is drawn, and is refused if a file it shows is missing. | `a_cover_is_as_large_as_the_video_and_becomes_the_poster`, `a_picture_is_written_in_the_format_of_its_name`, `a_cover_replaces_a_file_only_once_it_is_drawn`, `a_name_without_an_ending_gets_one_but_takes_no_other_files_place`, Rune `cover-save` |
| PUB-08 | A project with a cover shows it as its picture in lists. | `a_cover_is_as_large_as_the_video_and_becomes_the_poster` |
| PUB-09 | An agent has a guide for covers and posts, can look at the cover and is told how long the post is. It changes them only when asked to. | `an_agent_can_look_at_the_cover_and_sees_how_long_the_post_is`, `fframes_works_without_project_files_or_cli_skill_discovery`, `new_duplicate_and_adopt_share_the_embedded_guides`, Rune `post-ask` |
| MEDIA-01 | Library reuse checks the source and uses destination frame rate. | `library_reuse_checks_the_file_before_copying_and_uses_destination_fps` |
| VIDEO-01 | Preview and decoded MP4 match the authored frame and audio cue. | [Golden projects](../../crates/render/GOLDEN.md) |
| EXP-01 | Cancelling an export preserves the destination file. | `a_cancelled_export_keeps_the_file_that_was_there` |
| CHAT-01 | Project trust belongs to the original folder on this computer. CLI permission checks remain enabled. | `trust_stays_on_this_machine_and_with_the_original_project_folder`, `no_agent_may_skip_its_permission_checks` |
| CHAT-02 | Switching agents restores only supported choices. Abilities belong to one request. | `switching_agents_restores_only_supported_models_and_efforts`, `abilities_are_request_scoped_and_legacy_tools_still_load` |
| CHAT-03 | Everything said in Chat can be selected and copied. Selected words are copied before clips. A copied answer has no markup and leaves nothing out. | `an_answer_is_copied_without_its_markup`, Rune `chat-copy` |
| CHAT-04 | Code, commands and raw errors are folded, never dropped. Scripts and captions stay in sight. A permission request shows what would run. | `code_is_put_away_but_wording_stays`, `what_plain_words_leave_out_can_be_looked_up`, Rune `chat-reply` |
| CHAT-05 | Sending a failed request again needs the same approval as any message. It asks first if the turn may have been billed. | `a_turn_is_told_from_the_answers_inside_it`, `only_making_sound_can_bill_twice`, Rune `chat-retry` |
| DNA-01 | Use only the approved style version for a request. Exclusions stay with the project pin. | `reviewed_defaults_stay_with_the_pin_and_detachment_survives_restore`, Rune `dna-pin`, `dna-agent`, `dna-variants` |
| DNA-02 | A proposal only edits a matching draft after review. Excluding a move must preserve the original rule. | `excluding_either_end_of_a_move_preserves_the_original`, Rune `dna-proposal` |
| DNA-03 | Only eligible manual edits can suggest lessons. Checks respect range and locks. | `project_learning_excludes_other_styles_and_temporary_edits`, `a_project_observation_never_includes_script_and_a_fix_is_one_undo`, Rune `dna-lesson` |
| DNA-04 | Canceling creation or duplication leaves no profile. Editing saved cases preserves unrelated input. Source edits stay separate from the draft until promoted. | Rune `dna-cancel`, `dna-duplicate`, `dna-manage`, `dna-delete`, `dna-briefs`, `dna-notes`, `dna-rules` |
| AI-01 | Respect caps. Local preparation failure releases the reservation. Ambiguous submission keeps it and restart must not replay. | `atomic_plan_and_budgets`, `local_read_failure_releases_reservation_but_timeout_does_not`, `restart_never_resubmits_and_keeps_results` |
| AI-02 | Place a generated sound once. Undo restores the timeline and retains usage. Dependent cues use actual duration. | [Provider simulator](../../crates/app/src/ai/simulator.rs) |
| AI-03 | Missing credentials block transport. An unreadable replacement catalog preserves the old key. | `offline_and_missing_secrets_never_reach_transport`, `invalid_key_and_empty_or_unreadable_catalog_block_replacement` |
| AI-04 | Emotion generation uses the same quote path from Chat and Tools. Only an authenticated server can grant access. Recovery and Chat retry never submit an accepted or ambiguous operation again. | [Managed simulator](../../crates/app/src/account/simulator.rs), Rune `generation-short`, `generation-retry`, `generation-balance` |
| AI-05 | A selected clip sends its original footage, muted by default. Composite layers and mixed sound require the corresponding user choices. | `five_seconds_from_original_excludes_other_layers_until_preview_and_sound_are_selected`, Rune `generation-input` |
| AI-06 | A generated result belongs to its original account and project. Same-turn placement requires an explicit request. Undo keeps Media. | `running_turn_can_use_new_media_once_and_undo_keeps_it`, `a_subject_or_visual_edit_is_not_an_instruction_to_change_the_timeline`, `video_recovers_by_key_then_only_explicit_edits_use_the_frozen_source`, Rune `generation-chat` |
| SET-01 | Retrying a model download preserves a concurrent manual choice. Reuse verified models offline. | `completion_after_retry_preserves_concurrent_manual_selection`, `atomic_install_and_offline_reuse` |
| ACC-01 | Signing in finishes in the app, not through the link that reopens it: a link from outside changes nothing. Being offline never signs anybody out. | `a_link_from_outside_never_signs_in`, `sign_in_waits_for_the_browser_and_survives_a_lost_connection`, Rune `sign-in-offline` |
| ACC-02 | The sign-in is encrypted on this Mac and only sent to the server that gave it. | `a_token_only_goes_to_the_server_that_gave_it`, `swapping_account_directories_fails_authentication` |
| ACC-03 | Opening checkout and returning to the app grant nothing. Keep the original purchase key through an ambiguous response and wait for authenticated confirmation. | `checkout_is_pending_on_early_return_and_reuses_the_same_intent`, Rune `generation-wallet` |
| BRAND-01 | Use the saved kit revision for a project. Keep project exceptions local to the reviewed clip and change. | `pins_are_independent_of_the_live_draft_and_other_projects`, `keep_exception_survives_reopen_but_not_reused_clip_id_or_updated_target`, Rune `brand-exception` |
| BRAND-02 | Change only confirmed fields and targets. Preview and apply the same group, with one undo. | `same_logo_outside_the_selection_or_target_track_never_moves`, `brand_frame_and_decoded_mp4_show_the_logo_only_in_range`, Rune `brand-preview`, `brand-audit`, `brand-undo` |
| BRAND-03 | Text-only kit suggestions require separate review. Omit historical content outside the approved draft and scope. | `scoped_history_does_not_leak_into_a_later_turn`, `editing_a_draft_invalidates_prior_chat_context`, Rune `brand-proposal` |
| BRAND-04 | Restoring a kit preserves pins. Updating a variant requires a reviewed draft and preserves local changes. | `trash_blocks_stale_writes_and_restores_exact_pins`, Rune `brand-recovery`, `brand-variant`, `brand-update` |
| BRAND-05 | Review scoped samples before sending. Packages contain only saved assets and content. Logo-only edits cannot change fonts. | Rune `brand-sources`, `packages_only_share_the_published_content_and_verify_assets_before_import`, `packages_cannot_smuggle_text_attributes_into_logo_only_reviews` |
| BRAND-06 | Check glyph coverage before applying a project-local font. Report spelling differences without changing text. | `brand_font_multiscript_coverage_preview_mp4_and_recovery`, `protected_spelling_is_a_scoped_note_even_without_style_changes` |
| UI-01 | Search retains focus when typing. Chat shortcuts open the matching menu. Narrow layouts keep items reachable. | [Rune scenarios](../../tests/ui/README.md) |

For changes to approvals also exercise Allow once, switching agents and revoking
trust while a turn waits in the queue. For cache changes verify original files survive.
These are review obligations beyond the evidence above. Keep secrets, private projects
and paid requests out of fixtures, logs and screenshots.
