"""Exercise the WSL adapter with an isolated dummy CLI. No account data."""
import importlib.util
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import unittest
from unittest.mock import patch

module = Path(__file__).resolve().parents[1] / "src-tauri/src/services/antigravity/wsl.py"
spec = importlib.util.spec_from_file_location("agy_wsl", module)
agy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agy)


@unittest.skipUnless(hasattr(os, "pidfd_open") and hasattr(signal, "pidfd_send_signal"), "Linux pidfd")
class SessionTests(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.exe = Path(root.name) / "agy"
        shutil.copy(shutil.which("sleep"), self.exe)
        self.child = subprocess.Popen([self.exe, "25"])
        self.addCleanup(self.child.wait)
        self.addCleanup(self.child.kill)
        # Expose only this test's fixture in the process inventory.
        entries = patch.object(Path, "iterdir", return_value=[Path("/proc") / str(self.child.pid)])
        entries.start()
        self.addCleanup(entries.stop)

    def test_exit_and_recheck(self):
        with self.assertRaises(ValueError):
            agy.ensure_stopped(self.exe)
        agy.stop_sessions(self.exe)
        self.assertEqual(self.child.wait(2), -signal.SIGTERM)
        agy.ensure_stopped(self.exe)

    def test_same_name_different_installation(self):
        with self.assertRaisesRegex(ValueError, "不同安装路径"):
            agy.stop_sessions(shutil.which("sleep"))
        self.assertIsNone(self.child.poll())

    def test_other_user_is_not_touched(self):
        with patch.object(os, "getuid", return_value=os.getuid() + 1):
            agy.stop_sessions(self.exe)
        self.assertIsNone(self.child.poll())

    def test_restarted_process_prevents_write(self):
        with patch.object(agy, "keyring", return_value=(None, None)), patch.object(
            agy, "read", return_value=None
        ), patch.object(agy, "write") as write:
            with self.assertRaisesRegex(ValueError, "重新启动"):
                agy.switch(self.exe, {})
            write.assert_not_called()


if __name__ == "__main__":
    unittest.main()
