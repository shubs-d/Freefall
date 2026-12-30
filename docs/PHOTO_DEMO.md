# How Freefall edits a picture

Freefall controls a desktop. Pinta does the image processing. Gemini receives a screenshot and the goal and returns tool calls. The demo prompt supplies the shortcuts, so this tests execution and visual verification. Finding the right menu independently would be a separate experiment.

## Follow one turn in the code

1. [run.rs](../apps/cli/src/run.rs) loads the profile, keychain credential, policy settings and display backend. The desktop app also uses the Rust CLI library.
2. [agent.rs](../apps/cli/src/agent.rs) captures the screen, applies configured redaction rectangles, scales the picture and combines it with the task and tool definitions. The model sees the latest frame in Fast mode. Older screenshots are omitted from the conversation.
3. [gemini.rs](../crates/providers/src/gemini.rs) sends an HTTPS request and parses streamed events. One response may include several actions. Freefall can begin a complete tool call while the rest arrives.
4. The agent maps targets to screen coordinates when needed, checks policy, watches for a change of app between calls and uses the input backend. Here Ctrl+Shift+G applies black and white and Ctrl+S saves the copy.
5. Freefall waits for visible change to settle. Fast samples the brightness of 64 screen regions directly from redacted pixels. This avoids resizing and JPEG compression for intermediate frames. Small changes can escape this heuristic. Balanced and Careful retain the filmstrip path.
6. A fresh screenshot lets Gemini check its work and call done. Separately, the script checks the saved PNG for dimensions, equal RGB channels and similarity to the source luminance. An audit chain records events. A valid chain alone says nothing about the quality of the edit.

## Reproduce on Linux

Install Rust, Python with Pillow, Pinta, Xvfb with xvfb-run and xauth, Openbox, dbus-run-session and FFmpeg with x11grab and libx264. Run from the repo root with a colorful, non-private image you have permission to share.

```bash
# Scripted local rehearsal, no inference
bash evals/demo_photo.sh ~/Pictures/sample.jpg

# Live run using the Gemini key in the OS keychain
MODE=gemini bash evals/demo_photo.sh ~/Pictures/sample.jpg
```

The script prints a temporary directory with before.png, edit.png, the MP4 and audit logs. Copy the video out before temporary storage is cleared. The working copy fits within 840 × 480. The original is untouched. Xvfb provides a separate display, not filesystem isolation. Live mode sends screenshots and task context to Google. Check your project's quota and billing first. MODEL can override the default model. The three-turn limit does not cap transport retries.

## Understand the numbers

Use wall time to measure a task. First action latency measures when a turn starts acting. Model time overlaps action time because calls execute during streaming. Adding those two numbers double counts some time. Measure multiple runs and include failures before claiming typical performance.

```bash
cargo test --release -p freefall-capture benchmark_settle_samples -- --ignored --nocapture
```

This measures a synthetic solid 1080p frame in memory, excluding capture, network and waiting. It does not predict total task speed.

## Earlier live result before shortcut batching

See [the newer paired benchmark](OMARCHY_BENCHMARK.md) for current timings and scope.

With Gemini 3.5 Flash-Lite, the first run took 12.58 seconds. Gemini narrated, edited and saved. The PNG passed verification, but the agent reported failure because it exhausted three turns before confirming. After suppressing standalone narration in Fast mode with speech off, the next run edited, saved and confirmed in 9.57 seconds. It still used separate turns for each shortcut. About 8.95 seconds went to waiting for first responses across the three requests. Network and model timing varied. Two runs cannot establish an average speedup.

For a public recording use your own vivid color photo. Show the short prompt including the shortcut hint, leave the clock running, and show the saved copy beside the original. For a harder follow-up, remove the shortcut hint and measure how often it can discover the controls on its own.

## LinkedIn draft

My desktop agent saved the image and still reported failure.

I built Freefall, an open-source desktop agent in Rust, with AI coding tools. To understand where the time went, I gave it three turns to make a picture black and white in Pinta.

Gemini spent the first turn telling me what it was going to do. That left enough time to edit and save, but no turn to check the result.

I changed Fast mode to skip progress captions when speech is off. In the recorded run it edited, saved and confirmed in 9.57 seconds. A separate check verified the saved pixels.

I supplied the keyboard shortcuts in the prompt. My next test is whether it can find the controls on its own.

What desktop workflow would you try?

https://github.com/shubs-d/Freefall
