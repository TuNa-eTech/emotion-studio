# Work in several projects at once

- User goal: open and edit another project while an agent works, without a limit on how many projects
  have one. Before, a turn locked the whole app, and opening another project dropped undo steps and
  imports.
- Risk: high, as a mistake would write into the wrong project. Affects `crates/app` only. Rules:
  DESK-01 to DESK-04, CHAT-06, CHAT-08, AI-01. Preserved: one turn per project, the lock on a
  project while its agent edits it, CLI permission checks, consent and charges.
- The owner decided: no limit on agents across projects, and a question before quitting.

## Design

`Studio` holds one project in its fields. `Desk` in `crates/app/src/desk.rs` holds the same fields for
each project that is not on screen. `swap_desk` exchanges the two and names every field, so one that
is added to `Desk` and forgotten there does not compile. `with_desk` swaps a project in, runs the
code that the open project uses too, and swaps it out. `off_screen` is set meanwhile: code that
touches the preview, panels, pages or thumbnails on the timeline has to check it.

The preview engine, exporter, pages, panels, account, importer and AI queue are shared. Imports are
counted and stopped by project. The ten projects used last keep their undo steps. One with work or
unseen news is never let go.

| Given | When | Observable outcome | Test or evidence |
| --- | --- | --- | --- |
| Agents in three projects | They end in another order | Each change and answer is in its project. One undo takes back a turn | `agents_work_in_several_projects_and_each_change_stays_in_its_own` |
| An agent elsewhere | It asks, writes and ends | Typing, selection, panels and preview stay. The list tells. The question opens with the project | `what_happens_elsewhere_leaves_the_screen_alone`, Rune `desk-*` |
| A message waits for a turn | Another project is open when the turn ends | It is sent once, with the project's own model | `emotion_studio_turns`, `a_project_with_an_agent_keeps_its_model_and_its_messages` |
| Paid images are being made | Another project is open | They arrive in the project that asked, with one request each | `emotion_studio_turns` |
| An import runs | Another project is opened | The files arrive in the first one | `files_come_into_the_project_they_were_dropped_on` |
| The folder is replaced | Its agent works elsewhere | The turn stops and the new folder is not written | `an_agent_elsewhere_stops_when_its_folder_is_replaced` |
| Two agents work | The app quits | It asks first. What they changed stays | `a_project_with_an_agent_cannot_be_moved_and_closing_keeps_its_changes`, Rune `desk-quit-small` |

## Recovery and compatibility

The project format is unchanged. Waiting messages are saved with the chat and come back as drafts
after a restart. Nothing that may have been billed is sent again. Jobs still queued for a project
that goes to the Trash return to review.

## Review

- Five projects with agents cost about 0.05 ms at each look in a debug build.
- Not covered: several windows, two projects side by side, several exports at once.
- A video template that an agent proposes waits until the one before it is saved or dropped.
