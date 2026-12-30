# Phase 2 on Omarchy

## CUDA speech recognition

Install the English Whisper environment and model as described in the [README](../README.md#️-talk-to-your-desktop). On Linux, the following command builds the pinned pywhispercpp extension with CUDA for GPU 0. It requires a working NVIDIA driver, CUDA toolkit with nvcc, CMake, C++ compiler and Python 3.12 development headers. Set `JOBS` to limit parallel compilation.

```bash
bash scripts/install-speech-cuda.sh
```

The native extension lives under `$XDG_DATA_HOME/freefall/speech-cuda/native` (default `~/.local/share/freefall/speech-cuda/native`). Restart Voice Mode after installation. The CLI and Tauri app use the same resident worker. English auto-discovery selects CUDA when the module and NVIDIA device exist. An explicit speech model path keeps its configured driver. Set `FREEFALL_SPEECH_DEVICE=cpu` before launch to disable CUDA. A local Whisper CLI can handle failed worker requests. The speech worker never sends audio over the network. A selected cloud planner may still receive text.

For an optional functional check, use a short WAV containing speech. This reads the file, checks for a nonempty transcript and confirms the worker PID appears in NVIDIA compute processes. It does not execute commands. Set `FREEFALL_TEST_TEXT` to check a specific utterance.

```bash
FREEFALL_TEST_WAV=/path/to/sample.wav cargo test -p freefall-voice --lib cuda_transcribes_locally -- --ignored
```

## Local planning

With Ollama serving on localhost and `qwen3-vl:4b` installed, use the following in the command bar or CLI.

```bash
./target/release/freefall run '/workflow --ollama Save a note called note.txt that says "Ready."'
```

This explicit mode uses the loopback Ollama OpenAI-compatible endpoint. It sends the text goal and five semantic tool schemas, without desktop frames, configured cloud credentials or a fallback provider. Start the local server separately. Normal Workflow mode still tries exact rules first. Use `--local-only` for deterministic rules only. A planning-only integration check is available with `cargo test -p freefall-cli --lib ollama_local_plan -- --ignored`.

## Skills, regions and structured controls

The GUI agent builds a process-local SQLite FTS5 index over bundled app guidance. BM25 selects one card using the app family and user goal. Screen text and learned recipes never become trusted instructions. Existing action authorization is separate from retrieval.

For explicit click, select, find, read or locate requests, a unique small accessibility target or confident OCR word can trigger a first-turn detail crop. The image comes from the redacted capture. Coordinate conversion uses the crop mapping. Ambiguous matches retain the full desktop. Guide Mode keeps full context. Manual zoom remains available.

The browser adapter uses accessibility roles for links, buttons, tabs, menu items and toggles. Editors, file managers, Pinta, GIMP and Writer have their own role filters. The planner receives at most twelve labeled controls, with password fields excluded. Configured redaction rectangles suppress automatic control lists. Explicit element clicks require the original control to survive a fresh snapshot. Browser support depends on accessibility exposure and does not require remote debugging, a browser extension or access to cookies.

Hyprland application launches and focus changes subscribe to the local compositor event socket. Events wake window verification. Each check reads current compositor state and discards the event payload. Timed polling remains available if the socket is absent.

## Recipe lifecycle

The workflow runner records verified text previews and photo exports in `workflows.sqlite3` under Freefall's data directory. A preview must activate the expected viewer and restore the browser window. A photo export must succeed and match the requested dimensions. After two identical successes within 30 days, a request with the same exact goal may reuse the plan. Failure removes the record. The database retains up to 128 entries and uses a SHA-256 goal digest, argument spans and dimensions. The separate audit log can contain the original command.

The database stores no executable code, window handles, approval decisions or document contents. Reuse resolves current windows and rechecks policy, files and output collisions. Close Freefall and remove only `workflows.sqlite3` to clear learned plans. Use `/workflow --model` to explicitly replan.
