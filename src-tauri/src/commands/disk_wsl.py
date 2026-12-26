"""Invoked by the disk scanner with python3 -I -S, never through a shell."""
import fcntl
import hashlib
import json
import os
import pwd
import re
import stat
import sys
import time

DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
REVIEW_MIN_BYTES = 64 << 20


def identify(info):
    return (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns,
            info.st_ctime_ns, info.st_nlink, info.st_uid, info.st_mode)


def collect(base, uid, cutoff, review=None):
    total, skipped, items = 0, 0, []
    if not os.path.exists(base):
        return total, skipped, items
    if os.path.realpath(base) != base:
        return total, 1, items
    device = os.stat(base).st_dev
    folders, seen = {}, set()

    def failed(_):
        nonlocal skipped
        skipped += 1

    for root, dirs, files, fd in os.fwalk(base, onerror=failed):
        folder = os.fstat(fd)
        if folder.st_dev != device or (root != base and
                (folder.st_uid != uid or folder.st_mode & 0o022)):
            dirs.clear()
            skipped += 1
            continue
        parts = root.split('/')
        summary = None
        if review is not None and root != base:
            child = root[len(base) + 1:].split('/', 1)[0]
            summary = folders.setdefault(child, [0, 0])
            summary[1] = max(summary[1], folder.st_mtime, folder.st_ctime)
        cargo = (len(parts) >= 6 and parts[-5] == 'target'
                 and parts[-4] in ('debug', 'release') and parts[-3] == 'incremental'
                 and parts[-1].startswith('s-') and not parts[-1].endswith('-working')
                 and 'dep-graph.bin' in files
                 and os.path.isfile('/'.join(parts[:-3]) + '/.cargo-lock'))
        pip = root.startswith(base + '/pip/http-v2/') and base.endswith('/.cache')
        for name in files:
            try:
                info = os.stat(name, dir_fd=fd, follow_symlinks=False)
            except OSError:
                skipped += 1
                continue
            if not stat.S_ISREG(info.st_mode):
                continue
            if info.st_nlink > 1:
                if info.st_ino in seen:
                    continue
                seen.add(info.st_ino)
            total += info.st_blocks * 512
            if summary is not None:
                summary[0] += info.st_blocks * 512
                summary[1] = max(summary[1], info.st_mtime, info.st_ctime)
            if (uid == 0 or info.st_uid != uid or info.st_nlink != 1 or info.st_size == 0
                    or info.st_mtime > cutoff or len(items) >= 50000):
                continue
            if (cargo and (name in ('dep-graph.bin', 'query-cache.bin', 'work-products.bin')
                           or re.fullmatch(r'[a-z0-9-]{16,}\.o', name))
                    or pip and re.fullmatch(r'[a-f0-9]{56}\.body', name)):
                items.append((root, name, identify(info), cargo))
    if review is not None:
        for name, (size, newest) in folders.items():
            if size >= REVIEW_MIN_BYTES:
                days = max(0, int((time.time() - newest) / 86400))
                review.append(dict(label=base + '/' + name, total=size, idleDays=days))
    return total, skipped, items


def build_inventory(home, uid, budget=15):
    """Read-only. Project paths never enter the deletion list or its digest."""
    if not uid or not os.path.isabs(home) or home == '/' or os.path.realpath(home) != home:
        return [], False
    device = os.stat(home).st_dev
    deadline = time.monotonic() + budget
    rows, seen = {}, set()
    partial = False

    def failed(_):
        nonlocal partial
        partial = True

    for root, dirs, files, fd in os.fwalk(home, onerror=failed):
        if time.monotonic() > deadline:
            partial = True
            break
        folder = os.fstat(fd)
        if folder.st_dev != device or folder.st_uid != uid:
            dirs.clear()
            continue
        parts = root[len(home) + 1:].split('/') if root != home else []
        if 'target' not in parts:
            dirs[:] = [d for d in dirs if not d.startswith('.') and
                       d not in ('node_modules', 'vendor', 'state-generic', '__pycache__')
                       and (len(parts) < 7 or d == 'target')]
            continue
        index = parts.index('target')
        if len(parts) == index + 1:
            dirs[:] = [d for d in dirs if d in ('debug', 'release')]
            continue
        label = '~/' + '/'.join(parts[:index + 1])
        if len(parts) == index + 2 and ('.cargo-lock' not in files or
                                       not {'incremental', 'build', 'deps'}.intersection(dirs)):
            dirs.clear()
            continue
        row = rows.setdefault(label, dict(label=label, total=0, incremental=0))
        dirs[:] = [d for d in dirs if d not in ('.git', '.ssh', '.codex', 'state-generic')]
        for name in files:
            try:
                info = os.stat(name, dir_fd=fd, follow_symlinks=False)
            except OSError:
                partial = True
                continue
            if not stat.S_ISREG(info.st_mode) or info.st_uid != uid or info.st_dev != device:
                continue
            if info.st_nlink > 1:
                if info.st_ino in seen:
                    continue
                seen.add(info.st_ino)
            row['total'] += info.st_blocks * 512
            if parts[index + 2:index + 3] == ['incremental']:
                row['incremental'] += info.st_blocks * 512
    return [r for r in rows.values() if r['total'] >= REVIEW_MIN_BYTES], partial


def top_folders(rows):
    # The Windows caller waits for exit before draining its pipe. Bound the
    # encoded response as well as the number of rows, including escaped names.
    result = []
    for row in sorted(rows, key=lambda r: -r['total']):
        if len(json.dumps(result + [row])) <= 1400:
            result.append(row)
        if len(result) == 5:
            break
    return result


def remove(root, name, expected, cargo):
    # Reopen each directory relative to its parent. Never follow swapped symlinks.
    fd = os.open('/', DIRECTORY)
    lock = None
    try:
        for part in root.split('/')[1:]:
            child = os.open(part, DIRECTORY, dir_fd=fd)
            os.close(fd)
            fd = child
        if os.fstat(fd).st_uid != os.getuid() or expected[6] != os.getuid():
            return False
        if cargo:
            lock = os.open('../../../.cargo-lock', os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
            if not stat.S_ISREG(os.fstat(lock).st_mode):
                return False
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if identify(os.stat(name, dir_fd=fd, follow_symlinks=False)) != expected:
            return False
        os.unlink(name, dir_fd=fd)
        return True
    except OSError:
        return False
    finally:
        if lock is not None:
            os.close(lock)
        os.close(fd)


def fingerprint(label, items):
    return hashlib.sha256(json.dumps([label, sorted(items)]).encode()).hexdigest()


def main():
    uid = os.getuid()
    home = pwd.getpwuid(uid).pw_dir
    cutoff = time.time() - 7 * 86400
    roots = {'/var/tmp': '/var/tmp', '~/.cache': home + '/.cache'}
    rows, review, digests = [], [], {}
    if len(sys.argv) == 1:
        for label, base in roots.items():
            total, skipped, found = collect(base, uid, cutoff,
                                            review if uid and label == '/var/tmp' else None)
            rows.append(dict(label=label, total=total, skipped=skipped, count=len(found),
                             bytes=sum(entry[2][2] for entry in found)))
            if found and uid:
                digests[label] = fingerprint(label, found)
        projects, partial = build_inventory(home, uid)
        volume = os.statvfs('/')
        used = (volume.f_blocks - volume.f_bfree) * volume.f_frsize
        print(json.dumps(dict(rows=rows, digests=digests, root=uid == 0, used=used,
                              projects=top_folders(projects), partial=partial,
                              tempFolders=top_folders(review))))
        return

    # Only the backend supplies these tickets. Validate the complete argument
    # list before touching any files, then inspect only the confirmed scopes.
    if not uid:
        sys.exit(2)
    for arg in sys.argv[1:]:
        digest, _, label = arg.partition(':')
        if label not in roots or label in digests or not re.fullmatch('[a-f0-9]{64}', digest):
            sys.exit(2)
        digests[label] = digest
    removed = skipped = 0
    for label, expected in digests.items():
        total, unreadable, found = collect(roots[label], uid, cutoff)
        if fingerprint(label, found) != expected:
            rows.append(dict(label=label, stale=True))
            continue
        # Retain the build marker if an object in its session could not be removed.
        failed, busy = [], set()
        for entry in sorted(found, key=lambda e: e[1] == 'dep-graph.bin'):
            root, name = entry[:2]
            if (name == 'dep-graph.bin' and root in busy) or not remove(*entry):
                failed.append(entry)
                busy.add(root)
        removed += len(found) - len(failed)
        skipped += len(failed)
        row = dict(label=label, skipped=unreadable, count=len(failed),
                   bytes=sum(entry[2][2] for entry in failed))
        if failed:
            row['digest'] = fingerprint(label, failed)
        rows.append(row)
    print(json.dumps(dict(removed=removed, skipped=skipped, rows=rows)))


if __name__ == '__main__':
    main()
