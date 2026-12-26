"""Linux fixtures only. No WSL distribution required."""
import fcntl
import io
import json
import os
import runpy
import tempfile
import time
import unittest
from unittest.mock import patch
from pathlib import Path

helper = runpy.run_path(str(Path(__file__).resolve().parents[1] /
                            "src-tauri/src/commands/disk_wsl.py"))


@unittest.skipIf(os.getuid() == 0, 'root is read-only')
class CacheTest(unittest.TestCase):
    def test_cleanup_honors_only_the_confirmed_scope_and_digest(self):
        calls, removed = [], []
        versions = {'/var/tmp': 'original', '~/.cache': 'other'}

        def collect(base, *args):
            label = '/var/tmp' if base == '/var/tmp' else '~/.cache'
            calls.append(label)
            return 100, 0, [(base, versions[label], (1, 2, 100), False)]

        def invoke(*args):
            with patch('sys.argv', ['helper', *args]), patch('sys.stdout', new_callable=io.StringIO) as out:
                helper['main']()
                return json.loads(out.getvalue())

        with patch.dict(helper['main'].__globals__, collect=collect, build_inventory=lambda *_: ([], False),
                        remove=lambda base, *_: removed.append(base) or True):
            report = invoke()
            self.assertGreater(report['used'], 0)
            tickets = {key: digest + ':' + key for key, digest in report['digests'].items()}
            for arg in ['stale:/var/tmp', '0' * 64 + ':/home', tickets['/var/tmp']]:
                with self.assertRaises(SystemExit):
                    invoke(tickets['/var/tmp'], arg)
            self.assertEqual(removed, [])
            versions['~/.cache'] = 'changed'
            calls.clear()
            result = invoke(tickets['/var/tmp'])
            self.assertEqual(calls, ['/var/tmp'])
            self.assertEqual(removed, ['/var/tmp'])
            self.assertEqual(result['removed'], 1)
            stale = invoke(tickets['~/.cache'])
            self.assertTrue(stale['rows'][0]['stale'])
            self.assertEqual(removed, ['/var/tmp'])
            mixed = invoke(*tickets.values())
            self.assertEqual(mixed['removed'], 1)
            self.assertEqual(removed, ['/var/tmp', '/var/tmp'])

    def test_partial_cleanup_retries_only_remaining_files_with_their_marker(self):
        names = ['dep-graph.bin', 'query-cache.bin', 'work-products.bin']
        attempted = []

        def collect(base, *_):
            return 300, 0, [(base, name, (1, 2, 100), True) for name in names]

        def remove(_, name, *_args):
            attempted.append(name)
            if name == 'query-cache.bin' and attempted.count(name) == 1:
                return False
            names.remove(name)
            return True

        def invoke(digest):
            with patch('sys.argv', ['helper', digest + ':/var/tmp']), patch('sys.stdout', new_callable=io.StringIO) as out:
                helper['main']()
                return json.loads(out.getvalue())

        with patch.dict(helper['main'].__globals__, collect=collect, remove=remove):
            digest = helper['fingerprint']('/var/tmp', collect('/var/tmp')[2])
            first = invoke(digest)
            self.assertEqual((first['removed'], first['skipped']), (1, 2))
            self.assertEqual(names, ['dep-graph.bin', 'query-cache.bin'])
            self.assertTrue(invoke(digest)['rows'][0]['stale'])
            retry = invoke(first['rows'][0]['digest'])
            self.assertEqual((retry['removed'], retry['skipped']), (2, 0))
            self.assertNotIn('digest', retry['rows'][0])
            self.assertEqual(attempted, ['query-cache.bin', 'work-products.bin', 'query-cache.bin', 'dep-graph.bin'])

    def test_builds_and_temp_sizes_are_inventory_only(self):
        with tempfile.TemporaryDirectory() as root, patch.dict(
                helper["collect"].__globals__, REVIEW_MIN_BYTES=1):
            home = Path(root)
            profile = home / 'project/target/debug'
            session = profile / 'incremental/crate/s-test'
            session.mkdir(parents=True)
            (profile / '.cargo-lock').touch()
            obj = session / 'module.o'
            obj.write_bytes(b'fixture')
            os.link(obj, session / 'alias.o')
            (home / 'linked').symlink_to(profile.parent.parent)
            extra = home / 'unrelated/target/debug/build'
            extra.mkdir(parents=True)
            (extra / 'keep').write_bytes(b'keep')
            size = obj.stat().st_blocks * 512
            rows, partial = helper['build_inventory'](root, os.getuid())
            self.assertFalse(partial)
            self.assertEqual(rows, [dict(label='~/project/target', total=size, incremental=size)])
            self.assertEqual(helper['build_inventory'](root, 0)[0], [])
            self.assertTrue(helper['build_inventory'](root, os.getuid(), budget=0)[1])
            review = []
            _, _, items = helper['collect'](root, os.getuid(), time.time(), review)
            self.assertEqual(items, [])
            self.assertTrue(any(r['label'].endswith('/project') and r['total'] == size
                                and r['idleDays'] == 0 for r in review))
            self.assertTrue(obj.is_file())

    def test_rankings_bound_count_and_encoded_size(self):
        rows = [dict(label=str(i), total=i) for i in range(10)]
        rows.append(dict(label='大' * 500, total=999))
        self.assertEqual([r['total'] for r in helper['top_folders'](rows)], [9, 8, 7, 6, 5])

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
