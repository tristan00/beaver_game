import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "cycle"))
import agent
import run


class CycleTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.enterContext(patch.dict(os.environ, BEAVER_AGENT='["fake"]'))
        self.enterContext(patch.object(agent, "archive", self.root))
        self.enterContext(patch.object(run, "repo", self.root))
        self.enterContext(patch.object(run, "run", self.root, create=True))

    def test_video_deferred_and_cached_stage_skipped(self):
        answers = [(0, "Build passed. Blocked on mature colony FPS."), (0, "Deferred FPS\nREADY_FOR_CAPTURE")]
        with patch.object(agent, "invoke", side_effect=answers) as worker, patch.object(run, "checkpoint") as save:
            for _ in range(2):
                self.assertEqual(run.implement("game-1", "Repair HUD"), "Deferred FPS")
            self.assertIn("independent build reviewer", worker.call_args.args[3])
            self.assertEqual(worker.call_count, 2)
            save.assert_called_once_with("game-1", "Deferred FPS")

    def test_failed_build_never_advances(self):
        with patch.object(agent, "invoke", return_value=(1, "Failed\nREADY_FOR_CAPTURE")) as worker:
            with self.assertRaises(RuntimeError):
                run.implement("pilot-1", "Repair pilot")
        self.assertEqual(worker.call_count, 3)
        self.assertFalse((self.root / "pilot-1.md").exists())
        self.assertEqual(json.loads((self.root / "status.json").read_text())["state"], "failed")

    def test_bad_verdict_retried_before_cache(self):
        answers = [(0, "RETRY P5\nCOMPLETE"), (0, "RETRY P2\nCOMPLETE")]
        with patch.object(agent, "invoke", side_effect=answers):
            report = agent.dispatch(self.root, "review", self.root, "Verify", validate=run.verdict)
        self.assertEqual(report, "RETRY P2")

    def test_idle_process_tree_stopped(self):
        with patch.object(subprocess, "Popen") as process, patch.object(subprocess, "run") as kill, patch.object(os, "killpg", create=True) as group:
            child = process.return_value.__enter__.return_value
            child.wait.side_effect = subprocess.TimeoutExpired("worker", 15)
            child.poll.return_value = None
            child.pid = 123
            with tempfile.TemporaryFile() as log, patch.object(agent.time, "monotonic", side_effect=[0, 15, 1230]):
                with self.assertRaises(TimeoutError):
                    agent.invoke([], self.root, {}, "", log, "test", 1, None)
            self.assertTrue(kill.called if os.name == "nt" else group.called)

    def test_video_growth_prevents_idle_timeout(self):
        movie = self.root / "play.mp4"
        def wait(timeout):
            if movie.exists():
                return 0
            if child.wait.call_count == 2:
                movie.write_bytes(b"frames")
            raise subprocess.TimeoutExpired("worker", timeout)

        with patch.object(subprocess, "Popen") as process, tempfile.TemporaryFile() as log:
            child = process.return_value.__enter__.return_value
            child.wait.side_effect = wait
            with patch.object(agent.time, "monotonic", side_effect=[0, 15, 1230]):
                self.assertEqual(agent.invoke([], self.root, {}, "", log, "test", 1, movie), (0, ""))


if __name__ == "__main__":
    unittest.main()
