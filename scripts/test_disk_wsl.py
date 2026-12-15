"""Linux fixtures only. No WSL distribution required."""
import fcntl
import os
import runpy
import tempfile
import time
import unittest
from pathlib import Path

helper = runpy.run_path(str(Path(__file__).resolve().parents[1] /
                            "src-tauri/src/commands/disk_wsl.py"))


@unittest.skipIf(os.getuid() == 0, 'root is read-only')
class CacheTest(unittest.TestCase):
    def test_downloads_exclude_recent_hardlinked_and_unrelated_files(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root) / ".cache"
            folder = base / "pip/http-v2/a/b/c"
            folder.mkdir(parents=True)
            cutoff = time.time() - 7 * 86400
            for name in ["a" * 56 + ".body", "b" * 56 + ".body", "notes.body"]:
                path = folder / name
                path.write_text("fixture")
                os.utime(path, (cutoff - 1, cutoff - 1))
            os.link(folder / ("b" * 56 + ".body"), base / "link")
            (folder / ("c" * 56 + ".body")).write_text("recent")
            found = helper["collect"](str(base), os.getuid(), cutoff)[2]
            self.assertEqual([entry[1] for entry in found], ["a" * 56 + ".body"])
            self.assertEqual(helper["collect"](str(base), 0, cutoff)[2], [])

    def test_generated_only_and_recheck(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root) / ".cache"
            profile = base / "app/target/debug"
            session = profile / "incremental/moxu-01/s-123"
            session.mkdir(parents=True)
            lock = profile / ".cargo-lock"
            lock.touch()
            cutoff = time.time() - 7 * 86400
            for name in ["dep-graph.bin", "query-cache.bin", "main.rs", "private.o"]:
                path = session / name
                path.write_text("data")
                os.utime(path, (cutoff - 1, cutoff - 1))
            (session / "work-products.bin").write_text("recent")
            (base / "linked").symlink_to(profile)
            entries = helper["collect"](str(base), os.getuid(), cutoff)[2]
            self.assertEqual({e[1] for e in entries}, {"dep-graph.bin", "query-cache.bin"})
            with lock.open() as f:
                fcntl.flock(f, fcntl.LOCK_EX)
                self.assertFalse(helper["remove"](*entries[0]))
            (session / entries[0][1]).write_text("replaced")
            self.assertFalse(helper["remove"](*entries[0]))
            self.assertTrue(helper["remove"](*entries[1]))
            self.assertTrue((session / "main.rs").exists())
            self.assertTrue((session / "work-products.bin").exists())


if __name__ == "__main__":
    unittest.main()
