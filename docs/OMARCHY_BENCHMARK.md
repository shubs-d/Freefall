# Freefall on Omarchy

## When commands stay local

With a live provider selected, the CLI, desktop command bar and finalized voice commands share the same router. On an active Hyprland Wayland session the following exact intents run without model setup. Use `freefall run "current workspace" --local-only` to require a local match. Unsupported commands then fail before inference. Omitting both a provider and this switch retains the CLI's existing fake fixture default.

| Intent | Evidence used |
|---|---|
| `current workspace`, `active window` | Compositor workspace ID or foreground class |
| `workspace 3`, `switch to workspace 3` | Active workspace becomes the requested ID, from 1 to 10 |
| `focus firefox`, `focus window org.gnome.Nautilus` | One exact case-insensitive class match. The active address must match that client |
| `open terminal`, `open browser`, `open files`, `open file manager` | A different active window with a recognized class in that category. Terminal launch requires policy confirmation |

Launch aliases also accept “launch”. A missing or ambiguous window, unsupported launcher, policy denial or verification timeout ends the local attempt. A dispatched application may still open after a timeout. There is no automatic model retry after dispatch. Unsupported natural-language prompts follow the regular provider path unless local-only is selected. Closing windows, arbitrary URLs and shell commands have no local shortcut.

These routes target Omarchy's Lua-based Hyprland dispatchers. Guide, dry run, fixtures and explicit X11 displays bypass native routing. Explicit display runs omit the host environment profile, host accessibility data, app notes and host launch/focus tools. An X display is not a filesystem sandbox.

Local commands that change the desktop use the policy engine, takeover monitor, gate, action log and compositor verification. Application launch recognition is intentionally conservative. A customized browser or terminal class may require extending the recognizer. Terminal approval still uses the CLI confirmation path. Without interactive input it can be refused.

## Perception and execution

The Linux AT-SPI worker looks for an active top-level window matching the observed title when available. It bounds traversal by time, depth and visited nodes. The caller waits up to 100 ms per query. The installed GTK 4 toolkit exposed a password entry as an unnamed text box. Freefall conservatively hands off on focused unnamed GTK text boxes, which can include normal fields. Missing, inaccessible or timed-out trees can still miss protected controls. Keep private content out of cloud captures.

The agent checks window identity and title during batches, refreshes accessibility after cooldowns, and limits a response to four mutating actions. It keeps the goal, corrections and recent action summaries across history resets. Short application hints cover Pinta, common browsers, file managers and terminals. The Pinta shortcut pair is a curated Fast-mode skill for requested grayscale and in-place save. It requires the same document, authorizes each key separately and restricts the subsequent model turn to verification. Other tasks still depend on the model returning compatible calls.

The desktop and voice processes can reuse an HTTP client for matching egress policies. Separate CLI invocations have separate pools. The cancellation check also runs while waiting on streamed model events. No live-video connection is established.

## Paired Gemini experiment

The pre-change binary was a release build of the working tree including the existing Fast capture improvements. The comparison used the same host, Pinta, 1280 × 720 Xvfb display, Sway sample wallpaper, Fast preset, three-turn cap and Gemini 3.5 Flash-Lite key. Both prompts supplied the shortcuts. Only the dedicated test display was captured. Measurements cover the CLI task from process launch to exit, excluding editor startup, compilation, video padding and the independent PNG check.

| Execution order | CLI seconds | Turns | Input tokens | Output tokens | PNG and agent outcome |
|---|---:|---:|---:|---:|---|
| Baseline A | 10.243 | 3 | 9,603 | 65 | Passed |
| Optimized A | 3.095 | 2 | 4,365 | 36 | Passed |
| Optimized B | 5.605 | 2 | 4,365 | 36 | Passed |
| Baseline B | 4.896 | 3 | 9,603 | 67 | Passed |

Mean time went from 7.570 s to 4.350 s in this small sample. One pair was slower. Input tokens fell 54.5% and turns fell from three to two in both comparisons. Cached tokens were zero. The runs combine skill selection, context trimming, batching and verification changes. They do not isolate any one change or establish a general latency improvement. The later CLI-only flag, control and native focus hardening were checked separately without further Gemini requests.

Two intermediate development runs are excluded from that comparison. One took 5.414 s and needed a separate save because Pinta places its modified marker after the filename. Another took 5.058 s and produced the correct file but repeated the edit and exhausted three turns. Those observations led to the title check and verification-only turn.

The separate checker compares the saved PNG dimensions, RGB channel equality and luminance against the original copy. The recording and audit chain are supporting evidence. Neither is the success criterion on its own.

## Native measurements and reproduction

On Hyprland 0.57.2, local queries took roughly 27–50 ms including CLI startup. Focusing a disposable GTK client took 335 ms. Switching to an unused workspace and back took 385 ms and 333 ms respectively. These used zero provider turns. The live password fixture returned focused protection state in about 16–19 ms. The three launcher categories were tested using a mock compositor to avoid opening personal apps.

From the repository root, run the following checks as appropriate. The GTK test briefly opens a disposable window. Its optional focus test opens a second window. It requires Python with PyGObject, GTK 4, Zenity and a working accessibility bus.

```bash
cargo test --workspace --locked
bash evals/omarchy_smoke.sh --focus
bash evals/demo_photo.sh /path/to/color-image.png
```

For a paired cloud comparison, save each release executable separately and use the same image and model. Each live invocation uses API quota. Only run this with a project whose billing settings you have checked.

```bash
MODE=gemini FREEFALL_BIN=/absolute/path/to/before bash evals/demo_photo.sh /path/to/color-image.png
MODE=gemini FREEFALL_BIN=/absolute/path/to/after bash evals/demo_photo.sh /path/to/color-image.png
```

Reverse the order for the second pair. Record the printed real time, per-turn token counts, independent check and CLI outcome, including failures. The printed cost is a profile estimate, not a billing statement.

## Natural-language workflows

These measurements predate deterministic routing and desktop focus restoration. The runner defaults to automatic routing. Use `--mode gemini` for the original forced-model comparison. Normal Workflow mode first tries a local match. From the command bar, preview can now recover a browser by window identity and focus history.

The release CLI and Tauri share an opt-in workflow runner. Freefall strips the mode prefix, then sends one user message, instructions for selecting one supported tool and five semantic function schemas. Gemini 3.5 Flash-Lite selects a tool and fills its arguments. Rust validates the request and handles execution. The request contains no keystrokes, example plans, prior notes, file reads or captured frames. This measures named capabilities. It does not measure visual reasoning in Pinta or general desktop navigation.

| Goal | CLI seconds | Model seconds | Input / output tokens | Independent check |
|---|---:|---:|---:|---|
| Open the local launch URL in my browser | 1.553 | 0.771 | 365 / 32 | Chromium GET and page title |
| Save launch.txt with the supplied sentence | 1.094 | 0.825 | 358 / 29 | Exact text |
| Rename draft.txt to brief.txt in Planning | 1.943 | 1.647 | 357 / 31 | Source gone and bytes intact |
| Center crop sky.png and export banner.png at 480 × 320 | 1.268 | 0.882 | 368 / 36 | Dimensions and mean per-channel error below 2 against Pillow |
| Show launch.txt in a viewer then return to my browser | 9.950 | 8.786 | 359 / 18 | Zenity title seen and original Chromium address restored |

These are the first independently successful timings for each goal across retries on Omarchy. Median 1.553 s, mean 3.162 s. Eight additional CLI attempts were stopped by physical input, including some before any tokens came back. One wait for browser focus expired and another browser fixture did not acquire focus before the test. The guard remained active. These observations cannot establish a first-attempt success rate for unattended use or a speedup over the earlier grayscale benchmark. The five completed calls used 1,807 input and 146 output tokens with no cached tokens reported. This excludes interrupted requests and does not measure billing.

CLI time includes startup, planning, native execution, and process exit sampled every 20 ms. Idle waits, fixture setup and subsequent independent checks are excluded. The browser action verifies focus only. The test also checks the served page. The preview test requires a focused browser and leaves the viewer open in normal use. An active command bar or terminal can prevent it from running. The benchmark launches the CLI in the background. It does not exercise the Tauri UI.

Run from the repository root with a configured Gemini key, a quiet Hyprland desktop, Chromium, Zenity, Python with Pillow, and the Sway blue wallpaper at the path in the script. The benchmark uses temporary data and briefly takes focus. Read the exact natural-language goals in [the runner](../evals/omarchy_workflows.py). Use `--first 5` for the viewer alone. Local mode forbids provider calls. Auto uses Gemini for misses. Gemini mode forces a model request per goal. Compare the printed route for each run. Each CLI invocation is a new process, so this benchmark cannot measure desktop cache hits.

```bash
cargo build --locked --release -p freefall-cli
python3 evals/omarchy_workflows.py --mode local
python3 evals/omarchy_workflows.py --mode auto
python3 evals/omarchy_workflows.py --mode gemini
```

## Automatic routing and speech follow-up

The automatic release CLI benchmark completed all five checks locally. A prior attempt stopped during browser launch on physical input. The completed retry took 2.555 s for Chromium, 0.243 s for text, 0.262 s for organization, 0.303 s for cropping, and 0.854 s for preview and return. All five reported zero model tokens. These runs used the CLI in a live Hyprland session. They do not validate command-bar focus restoration.

For speech, six offline eSpeak NG samples used US, Indian and British English voices in rotation. Each file was mono at 16 kHz. The comparison used the release Rust transcription example after other builds finished. Exact matches ignore punctuation and case. One pass per column, time in ms.

| Spoken reference | Voxtype base.en | Resident small.en first pass | Resident repeat |
|---|---:|---:|---:|
| Open terminal | 444 | 949 | 313 |
| Switch to workspace three | 450 | 308 | 333 |
| Open my browser | 505 | 296 | 319 |
| Show me the downloads folder | 449 | 312 | 331 |
| Crop the image and save it as a new file | 642 | 324 | 340 |
| Stop | 573 | 292 | 299 |
| Exact matches | 3/6 | 5/6 | 5/6 |

The worker loads on startup. The first request includes that wait. The warm median was 325 ms versus 477 ms for Voxtype. Both missed the workspace number. These times exclude endpoint detection, microphone capture and desktop actions. The synthetic clips do not establish real-world recognition quality. Reproduce with your own WAV clips without executing their transcripts.

```bash
cargo run --release --locked -p freefall-voice --example compare_stt -- /path/to/clips/*.wav
```
