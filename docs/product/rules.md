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
| MEDIA-01 | Library reuse checks the source and uses destination frame rate. | `library_reuse_checks_the_file_before_copying_and_uses_destination_fps` |
| VIDEO-01 | Preview and decoded MP4 match the authored frame and audio cue. | [Golden projects](../../crates/render/GOLDEN.md) |
| EXP-01 | Cancelling an export preserves the destination file. | `a_cancelled_export_keeps_the_file_that_was_there` |
| CHAT-01 | Project trust belongs to the original folder on this computer. CLI permission checks remain enabled. | `trust_stays_on_this_machine_and_with_the_original_project_folder`, `no_agent_may_skip_its_permission_checks` |
| CHAT-02 | Switching agents restores only supported choices. Abilities belong to one request. | `switching_agents_restores_only_supported_models_and_efforts`, `abilities_are_request_scoped_and_legacy_tools_still_load` |
| DNA-01 | Use only the approved style version for a request. Exclusions stay with the project pin. | `reviewed_defaults_stay_with_the_pin_and_detachment_survives_restore`, Rune `dna-pin`, `dna-agent`, `dna-variants` |
| DNA-02 | A proposal only edits a matching draft after review. Excluding a move must preserve the original rule. | `excluding_either_end_of_a_move_preserves_the_original`, Rune `dna-proposal` |
| DNA-03 | Only eligible manual edits can suggest lessons. Checks respect range and locks. | `project_learning_excludes_other_styles_and_temporary_edits`, `a_project_observation_never_includes_script_and_a_fix_is_one_undo`, Rune `dna-lesson` |
| AI-01 | Respect caps. Local preparation failure releases the reservation. Ambiguous submission keeps it and restart must not replay. | `atomic_plan_and_budgets`, `local_read_failure_releases_reservation_but_timeout_does_not`, `restart_never_resubmits_and_keeps_results` |
| AI-02 | Place a generated sound once. Undo restores the timeline and retains usage. Dependent cues use actual duration. | [Provider simulator](../../crates/app/src/ai/simulator.rs) |
| AI-03 | Missing credentials block transport. An unreadable replacement catalog preserves the old key. | `offline_and_missing_secrets_never_reach_transport`, `invalid_key_and_empty_or_unreadable_catalog_block_replacement` |
| SET-01 | Retrying a model download preserves a concurrent manual choice. Reuse verified models offline. | `completion_after_retry_preserves_concurrent_manual_selection`, `atomic_install_and_offline_reuse` |
| UI-01 | Search retains focus when typing. Chat shortcuts open the matching menu. Narrow layouts keep items reachable. | [Rune scenarios](../../tests/ui/README.md) |

For changes to approvals also exercise Allow once, switching agents and revoking
trust while a turn waits in the queue. For cache changes verify original files survive.
These are review obligations beyond the evidence above. Keep secrets, private projects
and paid requests out of fixtures, logs and screenshots.
