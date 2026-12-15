"""Run only via an explicit WSL action with python3 -I -S, never through a shell."""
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


def identify(info):
    return (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns,
            info.st_ctime_ns, info.st_nlink, info.st_uid, info.st_mode)


def collect(base, uid, cutoff):
    total, skipped, items = 0, 0, []
    if not os.path.exists(base):
        return total, skipped, items
    if os.path.realpath(base) != base:
        return total, 1, items
    device = os.stat(base).st_dev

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
            total += info.st_blocks * 512
            if (uid == 0 or info.st_uid != uid or info.st_nlink != 1 or info.st_size == 0
                    or info.st_mtime > cutoff or len(items) >= 50000):
                continue
            if (cargo and (name in ('dep-graph.bin', 'query-cache.bin', 'work-products.bin')
                           or re.fullmatch(r'[a-z0-9-]{16,}\.o', name))
                    or pip and re.fullmatch(r'[a-f0-9]{56}\.body', name)):
                items.append((root, name, identify(info), cargo))
    return total, skipped, items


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


def main():
    uid = os.getuid()
    home = pwd.getpwuid(uid).pw_dir
    cutoff = time.time() - 7 * 86400
    rows, items = [], []
    for label, base in [('/var/tmp', '/var/tmp'), ('~/.cache', home + '/.cache')]:
        total, skipped, found = collect(base, uid, cutoff)
        rows.append(dict(label=label, total=total, skipped=skipped, count=len(found),
                         bytes=sum(entry[2][2] for entry in found)))
        items.extend(found)
    digest = hashlib.sha256(json.dumps(sorted(items)).encode()).hexdigest()
    if len(sys.argv) == 1:
        print(json.dumps(dict(rows=rows, digest=digest, root=uid == 0)))
    elif sys.argv[1] == digest and uid != 0:
        removed = sum(remove(*entry) for entry in items)
        print(json.dumps(dict(removed=removed, skipped=len(items)-removed)))
    else:
        sys.exit(2)


if __name__ == '__main__':
    main()
