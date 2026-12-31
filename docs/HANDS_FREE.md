# Voice Mode on Omarchy

Click **Voice Mode** on the Command tab. Leave Guide off. Wait for the floating panel, say **Hey Freefall**, then look for **Listening**. Voice Mode stays awake for 90 seconds after each operation. You can also start a command with the wake phrase. The overlay shows live speech, progress and results. Wait for the result before giving the next command.

Speech recognition, supported media edits and Orbit Tap run locally. Other spoken requests go to the existing desktop agent, which can send the transcript and screen context to the selected provider. Guide and explicit workflow requests retain their original scope. The microphone remains active while waiting for the wake phrase. Voice activity detection skips inference on silence, but the local recognizer stays in memory and transcribes speech to detect the phrase. Anyone within microphone range can issue commands. Click **Stop Voice** to release the microphone and speech worker.

## Recording script

Use a short landscape video with clearly spoken audio named `demo.mp4` and a JPEG called `plane.jpg`. Names are examples. Use a simple, unique filename stem without punctuation. The photo and video do not need to be in the same directory.

| Say | Expected result |
| --- | --- |
| Hey Freefall | Activates the session |
| Show me the photo called plane | Opens the original and keeps it on screen |
| Remove the background | Uses the selected photo and switches to the transparent PNG when ready |
| Open the video called demo | Starts a fresh edit history |
| Trim the first two seconds | Removes the opening two seconds |
| Make it vertical | Center crops to 9:16 at 1080 × 1920 |
| Add subtitles | Transcribes the current audio locally and burns English captions into the video |
| Go back | Previews the preceding version and makes it current |
| Try again | Repeats the last edit on its original input |
| Add a fade | Fades the picture in and out |
| Export it | Saves another copy at 1080 pixels wide for portrait or 1920 pixels wide for landscape |
| Show activity | Closes the preview to reveal the log |
| Play the game | Starts Orbit Tap and its pixel player |
| Stop | Cancels work, closes the preview and returns to wake mode |

Other commands include “Make it square”, “Mute it”, “Play the result”, “Show my exports”, “Switch to workspace three” and “Go to sleep”. “Undo” and “Retry” also work when recognized. Go to sleep leaves the wake listener enabled. Stop does not delete completed versions.

## Files and limits

- Name matching checks the top level of Videos or Pictures, Downloads, Desktop and the Freefall workflows directory. “Open my video” and “Remove the background from my photo” require a single suitable file in the workflows directory, falling back to Videos or Pictures if empty. Duplicate names require renaming.
- The session stores new files in `$XDG_DATA_HOME/freefall/exports` (normally `~/.local/share/freefall/exports`). It never replaces originals. Each edit renders a separate version including retries. Watch free disk space. Undo changes the active version and leaves previous files intact.
- Use local MP4, MOV, MKV or WebM clips of up to 120 seconds, or JPEG and PNG images up to 16 MP. Previews mute audio to avoid triggering speech commands. Exports retain audio unless muted by command. Review captions, foreground edges and crop framing before posting.
- Orbit Tap is an original, randomized 12-target reaction game. The player reads the pixels of its own X11 canvas, finds the coral region, and sends window-local button events. It does not read target coordinates from the game state, move the desktop cursor or operate other games.
- Use the [local speech and GPU setup](../README.md) first. Voice Mode uses system Python 3 with Pillow 12.1+ and Tk, FFmpeg with libass, ffprobe, mpv, ImageMagick with X11 and XWayland. Photo cutouts use the separate Vulkan setup. CUDA and NVENC require working NVIDIA drivers. Video encoding can fall back to x264. The panel shows the selected speech backend and cloud status, not a GPU utilization meter.

Run `python3 evals/test_handsfree.py` for the offline session tests. They check command gating, cancellation and edit history without touching your desktop.
