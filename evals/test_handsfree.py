"""Offline checks for the desktop voice session. No microphone, network or real windows."""

import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

WORKER = Path(__file__).resolve().parents[1] / "apps/desktop/src-tauri/src/studio.py"


class VoiceTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.data = Path(directory.name)
        spec = importlib.util.spec_from_file_location("studio", WORKER)
        self.s = importlib.util.module_from_spec(spec)
        with patch.object(sys, "argv", ["studio", directory.name, "cpu"]):
            spec.loader.exec_module(self.s)
        self.s.emit = Mock()
        self.s.show = Mock()

    def test_feedback_is_visual_only(self):
        self.s.execute = Mock(side_effect=["Saved", ValueError("No clip")])
        for command in ("hey freefall", "export it", "retry", "!stop", None):
            self.s.messages.put(command)
        self.s.receive = lambda: None
        with patch.object(self.s.sp, "Popen") as process:
            self.s.session()
            process.assert_not_called()
        self.assertEqual(
            [event.args[0] for event in self.s.emit.call_args_list],
            ["sleep", "awake", "start", "done", "start", "error", "stop"],
        )

    def test_wake_and_sleep(self):
        self.s.execute = Mock(return_value="ok")
        for text in (
            "play the game",
            "hey free fall",
            "add subtitles",
            "go to sleep",
            "export it",
            "hey freefall make it vertical",
            "!stop",
            "play the game",
            None,
        ):
            self.s.messages.put(text)
        self.s.receive = lambda: None
        self.s.session()
        self.assertEqual(
            [c.args[0] for c in self.s.execute.call_args_list],
            ["add subtitles", "make it vertical"],
        )

    def test_versioned_export_undo_and_retry(self):
        source = self.data / "launch.mp4"
        source.write_bytes(b"original")
        self.s.history.append(source)
        self.s.video = lambda src, edit, dest: dest.write_bytes(b"edited")
        first = Path(self.s.execute("trim the first two seconds"))
        self.assertEqual(self.s.previous, (source, "trim 2"))
        self.s.execute("go back")
        self.assertEqual(self.s.history, [source])
        second = Path(self.s.execute("try again"))
        self.assertNotEqual(first, second)
        self.assertEqual(first.read_bytes(), second.read_bytes())
        self.assertEqual(source.read_bytes(), b"original")
        self.s.cancel.set()
        with self.assertRaises(InterruptedError):
            self.s.execute("add subtitles")
        self.assertEqual(len(list(first.parent.iterdir())), 2)

    def test_untrusted_speech_and_missing_files(self):
        self.s.run = Mock()
        with self.assertRaises(ValueError):
            self.s.execute("export it and delete the original")
        with self.assertRaises(ValueError):
            self.s.execute("switch to workspace eleven")
        with (
            patch.object(Path, "home", return_value=self.data),
            self.assertRaises(ValueError),
        ):
            self.s.execute("open my video")
        self.s.run.assert_not_called()

    def test_quoted_spoken_filename(self):
        folder = self.data / "workflows"
        folder.mkdir()
        photo = folder / "Plane.JPG"
        photo.touch()
        with patch.object(Path, "home", return_value=self.data):
            self.assertEqual(self.s.source("photo", '“plane”'), photo)

    def test_stop_during_work(self):
        with patch.object(sys, "stdin", [json.dumps("Stop!")]):
            self.s.receive()
        self.assertTrue(self.s.cancel.is_set())
        self.assertEqual(self.s.messages.get_nowait(), "!stop")


if __name__ == "__main__":
    unittest.main()
