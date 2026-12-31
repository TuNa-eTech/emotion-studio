# Compare project assistants

The [40 requests](../crates/app/src/account/measure/requests.json) use generated projects. Ten are core cases, twenty cover other everyday edits, and ten exercise unusual situations. The runner is an ignored Unix test. Ordinary tests never invoke a model or a personal CLI.

## Check the setup for free

Build before changing HOME. Run the emitted test executable directly with an absolute path. Keep the same isolated environment across the steps in this section.

```sh
cargo test -p emotion-studio --no-run
# Set TEST_BINARY to the executable printed above.
export HOME="$(mktemp -d)"
export RUNE_PREFS_DIR="$HOME/prefs" EMOTION_STUDIO_LIBRARY="$HOME/projects"
export EMOTION_STUDIO_JOINED_TEST="$HOME" EMOTION_STUDIO_TEST_USER=tester
touch "$HOME/isolated-worker-test"
unset EMOTION_STUDIO_AI_FIXTURE EMOTION_MEASURE_PAID EMOTION_MEASURE_MODEL
unset EMOTION_MEASURE_AGENTS EMOTION_MEASURE_REQUESTS EMOTION_MEASURE_RESUME
export EMOTION_STUDIO_API=http://localhost:9687
```

In a separate terminal in the service checkout, use a fresh state directory and the same offset for both servers. Seed output includes a disposable credential. Suppress it.

```sh
export DEV_PORT_OFFSET=900 DEV_STATE_DIR="$(mktemp -d)"
export CLOUDFLARE_DEV_REGISTRY_PATH="$DEV_STATE_DIR/registry"
pnpm db:migrate && pnpm db:seed >/dev/null
pnpm --parallel --filter @app-hub/api --filter @app-hub/cms dev
```

At the local CMS on port 6073, check the seed tester has Pro and grant enough development credits to cover two holds of 10,000 each. Confirm the published Emotion model `emotion-1` uses the simulated connection. The test verifies this before sending any message. Run in the isolated test terminal.

```sh
"$TEST_BINARY" --ignored --exact account::measure::scripted --nocapture
```

The two cases are `title` and `captions`. Each sends one scripted message through the local Worker and one to each fake program. The CLI fixtures run through Studio's real command builders and event readers. These timings only test the instrumentation. Stop the two servers and remove the disposable state and HOME when finished.

## Local acceptance

Before stopping the isolated servers, the ignored Unix tests in [acceptance.rs](../crates/app/src/account/joined/acceptance.rs) can exercise the full app and local ledger. Use the disposable offset-900 setup above with only the simulated `emotion-1` model published. These tests change settings in that disposable CMS. Run each case in a separate process, sequentially, so each sees its own balance change. Use a fresh Trial user once per seeded state.

```sh
for case in project writing duplicate stop crash pause ledger; do
  "$TEST_BINARY" --ignored --exact "account::joined::acceptance::$case" --nocapture || break
done
(
  export HOME="$(mktemp -d)"
  export RUNE_PREFS_DIR="$HOME/prefs" EMOTION_STUDIO_LIBRARY="$HOME/projects"
  export EMOTION_STUDIO_JOINED_TEST="$HOME" EMOTION_STUDIO_TEST_USER=trialaccept
  touch "$HOME/isolated-worker-test"
  "$TEST_BINARY" --ignored --exact account::joined::acceptance::trial --nocapture
  echo "Remove the disposable Trial home at $HOME"
)
```

The checks compare wallet balances with ledger entries and holds with unsettled turns. They cover one Undo, both writing features, duplicate openings, Stop, process exit during streaming, CMS pause and the last Trial message. The scripted run and local acceptance use simulated answers. Paid comparison and blind evaluation remain open. Windows support for the project `script` tool still needs a native build.

## Configure a real comparison

Only the account owner should run this section. In the CMS, select the app, open AI settings and choose Emotion. Add a chat connection, set the real model and its public alias, vision support, context and output sizes, effort options, prices per million tokens and message ceiling. Verify access, daily budget and open-turn limit. Testing a provider can incur charges. Approve the tested configuration, enable the desired default, compare changes and publish the draft. Pass only the public alias to Studio. Service instructions are in `docs/agent.md` in the service repository.

Use a **new** isolated HOME and the same isolated library and preferences setup as above. Point Studio to the account owner's approved service and sign in there from the isolated environment. Sign in separately to each chosen CLI in that environment. Keep personal CLI config directories and session stores outside the run. Install the scene engine for chart work and FFmpeg for uncached source analysis. For CLI runs, copy the built Studio executable to a private folder as `studio` and set `EMOTION_MEASURE_HELPERS` to that absolute folder. This supplies the CLI commands that work without a running UI. The runner uses Studio's normal restricted commands and refuses additional permission prompts. Live editor bridge operations are unavailable.

The following example authorizes six messages. Set the opt-in only on the command the account owner intends to run.

```sh
EMOTION_MEASURE_PAID=yes EMOTION_MEASURE_AGENTS=Emotion,Claude,Codex \
EMOTION_MEASURE_REQUESTS=title,captions EMOTION_MEASURE_LIMIT=6 \
EMOTION_MEASURE_MODEL=emotion-1 \
"$TEST_BINARY" --ignored --exact account::measure::paid --nocapture
```

The cap covers all agents and all attempts in the run. Each pair reserves one message, except `again` and `question`, which reserve two each. A structured answer to a question can stay inside the first message. The maximum for all 40 cases is 42 messages per agent. A message can involve multiple model calls. Credits depend on the selected service prices and actual usage. Personal CLIs use their own accounts. Counts by agent print before sending. Runs are serial with randomized agent order per request.

To resume, repeat the command with the same agent list, requests and model, adding `EMOTION_MEASURE_RESUME=<numeric run folder>`. Previously claimed pairs count toward the cap. Completed pairs and interrupted pairs are skipped. Check the latter against the account ledger manually. Raising the cap authorizes more messages. Keep the run folder intact.

## Judge and read results

Give reviewers only `blind.html` and its sibling `views/` directory from `out/measure/<time>/`. Open the file locally. The letters vary per request. Switch between Before and After and inspect each of the three frames. Compare the answer and visible result with the request. Mark each version Best, Equal or Unusable and add remarks. Save choices before closing. Blank ratings are excluded. Keep the key private until judgement is complete.

```sh
EMOTION_MEASURE_RESUME=1234567890 EMOTION_MEASURE_CHOICES=/absolute/path/choices.json \
"$TEST_BINARY" --ignored --exact account::measure::report::judge --nocapture
```

Replace the numeric placeholder before running. The offline command joins letters with `key.json` and writes `judgement.json`. Best outranks Equal, which outranks Unusable. Matching scores tie. Each pair has wins, equals and losses by category and overall. The lost list names requests and competitors.

Read `summary.md` for the four targets and `results.json` for individual observations. Missing values mean unavailable or inapplicable. Claude calls count distinct reported assistant message IDs. Codex turn totals do not establish a model-call count. Token counts use reported input plus output including cached input. First save is the first changed project observed through review, sampled about every 10 ms. The runner groups reviewed saves with History and compares one undo with the full original. A no-op has no undo result. Each pair folder holds the saved project and six pictures when rendering succeeds. Open-ended creative changes and chart source checks still need human review. Stills cannot establish the quality of audio edits.

## Measure the video template skill

Twenty [cases](../crates/app/src/account/measure/templates/cases.json) save or fill templates of films with a known answer, and twenty [requests](../crates/app/src/account/measure/templates/triggers.json) check whether an agent goes for templates at the right moment. Unlike the comparison above, every pair runs the whole app without its window in a process and library of its own, so the `studio template` commands work.

The app alone costs nothing and is the mark to beat. This prints its result on the ten saves. It got 39 of 43 parts and 6 of 10 cases on 31 December 2026.

```sh
cargo test -p emotion-studio films_have_answers -- --nocapture
```

Check the runner with a fake Claude, also for free. Use a new isolated `HOME`, `RUNE_PREFS_DIR` and `EMOTION_STUDIO_LIBRARY` as described at the start of this page, and touch `$HOME/isolated-worker-test`. Copy a debug build to a private folder as `studio`.

```sh
EMOTION_MEASURE_HELPERS=/absolute/folder \
"$TEST_BINARY" --ignored --exact account::measure::templates::run::scripted --nocapture
```

Only the account owner should run the next command. Sign in to the chosen agents in the isolated environment first. `EMOTION_MEASURE_REQUESTS` takes ids, or `save`, `fill` and `ask` for all of a kind. `EMOTION_MEASURE_SKILL=both` also runs each case with an agent that is told to leave the skill alone. `EMOTION_MEASURE_LANGUAGE=en` sends the English words. The limit counts every message, including the prepared answer to a question, and pairs of a run that is resumed.

```sh
EMOTION_MEASURE_PAID=yes EMOTION_MEASURE_AGENTS=Emotion,Claude EMOTION_MEASURE_MODEL=emotion-1 \
EMOTION_MEASURE_REQUESTS=save,fill EMOTION_MEASURE_SKILL=both EMOTION_MEASURE_LIMIT=92 \
EMOTION_MEASURE_HELPERS=/absolute/folder \
"$TEST_BINARY" --ignored --exact account::measure::templates::run::paid --nocapture
```

Read `summary.md` for each agent against the targets, then `log.txt` and `plan.json` of the pairs that failed. Fix the cause they share in the skill, never one case. `blind.html` shows the filled videos without names and is judged as above. Token counts are not recorded here. Antigravity is not part of the comparison.
