"""WSL AGY adapter. Credential payloads travel over stdio."""
import json
import os
import pathlib
import re
import select
import signal
import stat
import shutil
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack

HOME = pathlib.Path.home()
GEMINI = pathlib.Path(os.environ.get("GEMINI_HOME") or HOME / ".gemini")
TOKEN = pathlib.Path("antigravity-cli/antigravity-oauth-token")
ENV = dict(os.environ, AGY_CLI_DISABLE_AUTO_UPDATE="true", AGY_CLI_NONINTERACTIVE_HEADLESS="1")
for name in ("GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_APPLICATION_CREDENTIALS", "AGY_ADC_AUTH"):
    ENV.pop(name, None)


def run(args, timeout, env=ENV, **kwargs):
    return subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=env, **kwargs)


def binary():
    candidate = shutil.which("agy") or str(HOME / ".local/bin/agy")
    if not os.access(candidate, os.X_OK) or candidate.lower().endswith((".exe", ".cmd")):
        raise ValueError("此 WSL 用户未安装 Linux AGY CLI")
    return candidate


def read(path):
    try:
        with path.open("r", encoding="utf-8") as file:
            value = file.read(256001)
        if len(value) > 256000:
            raise ValueError("AGY 凭据文件过大")
        return value
    except FileNotFoundError:
        return None


def write(path, value):
    if value is None:
        path.unlink(missing_ok=True)
        return
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete=False) as file:
        temporary = pathlib.Path(file.name)
        try:
            file.write(value)
            file.flush()
            os.fsync(file.fileno())
            os.replace(temporary, path)
        finally:
            temporary.unlink(missing_ok=True)


def keyring():
    if os.environ.get("AGY_CLI_FORCE_FILE_TOKEN_STORAGE") == "1":
        return None, None
    tool = shutil.which("secret-tool")
    if tool is None:
        return None, None
    result = run([tool, "lookup", "service", "gemini", "username", "antigravity"], 5)
    if result.returncode == 0:
        return tool, result.stdout.strip()
    if not result.stderr.strip():
        return tool, None
    if any(text in result.stderr for text in ("ServiceUnknown", "Cannot autolaunch", "No such file", "not provided")):
        return None, None
    raise ValueError("无法读取 WSL 的 Antigravity Secret Service 凭据")


def store(tool, value):
    if not tool:
        return
    args = [tool, "store", "--label=gemini"] if value is not None else [tool, "clear"]
    if run([*args, "service", "gemini", "username", "antigravity"], 10, input=value).returncode:
        raise ValueError("无法更新 WSL 的 Antigravity Secret Service 凭据")


def matches_installation(proc, exe):
    target = pathlib.Path(exe).resolve(strict=True)
    running = proc / "exe"
    if running.samefile(target):
        return True
    # The updater renames the live binary to agy.<Unix nanoseconds>.old.
    # Read the kernel path directly, never follow an alias from another install.
    old = pathlib.Path(os.readlink(running))
    if (target.name != "agy" or old.parent != target.parent
            or not re.fullmatch(r"agy\.[0-9]{19}\.old", old.name)):
        return False
    current = target.stat()
    previous = running.stat()
    if any(info.st_uid not in (0, os.getuid()) or info.st_mode & 0o022
           for info in (target.parent.stat(), current, previous)):
        return False
    if current.st_uid != previous.st_uid or not stat.S_ISREG(previous.st_mode):
        return False
    try:
        return os.path.samestat(previous, old.lstat())
    except FileNotFoundError:
        return False


def sessions(exe):
    for proc in pathlib.Path("/proc").iterdir():
        if not proc.name.isdigit() or int(proc.name) == os.getpid():
            continue
        try:
            if proc.stat().st_uid != os.getuid() or (proc / "comm").read_text(errors="replace").strip() != "agy":
                continue
            if not matches_installation(proc, exe):
                raise ValueError("检测到不同安装路径的 AGY，未自动结束该进程，账号未切换")
            yield proc
        except (FileNotFoundError, ProcessLookupError):
            continue
        except PermissionError as error:
            raise ValueError("无法核实 WSL AGY 进程权限，账号未切换") from error


def ensure_stopped(exe):
    if next(sessions(exe), None) is not None:
        raise ValueError("AGY 在切换期间重新启动，账号未切换，请重试")


def stop_sessions(exe):
    # Pin identity before signalling. Never use a process group or stop the distro.
    poll = select.poll()
    handles = set()
    with ExitStack() as stack:
        for proc in sessions(exe):
            if not hasattr(os, "pidfd_open") or not hasattr(signal, "pidfd_send_signal"):
                raise ValueError("自动退出 AGY 需要支持 pidfd 的 WSL 内核和 Python 3.9 或更高版本")
            try:
                fd = os.pidfd_open(int(proc.name))
                stack.callback(os.close, fd)
                if (proc.stat().st_uid != os.getuid()
                        or (proc / "comm").read_text(errors="replace").strip() != "agy"
                        or not matches_installation(proc, exe)):
                    raise ValueError("AGY 进程已变化，请重试")
                handles.add(fd)
                poll.register(fd, select.POLLIN)
            except (FileNotFoundError, ProcessLookupError):
                continue
            except OSError as error:
                raise ValueError("无法安全识别 WSL AGY 会话，账号未切换") from error
        for fd in handles:
            try:
                signal.pidfd_send_signal(fd, signal.SIGTERM)
            except ProcessLookupError:
                pass
            except OSError as error:
                raise ValueError("无法自动退出 WSL AGY，账号未切换") from error
        end = time.monotonic() + 5
        while handles:
            ready = poll.poll(max(0, int((end - time.monotonic()) * 1000)))
            if not ready:
                raise ValueError("等待 WSL AGY 退出超时，账号未切换")
            for fd, _ in ready:
                poll.unregister(fd)
                handles.remove(fd)
    ensure_stopped(exe)


def switch(exe, credential):
    tool, old_secret = keyring()
    path = GEMINI / TOKEN
    previous = read(path)
    encoded = json.dumps(credential, ensure_ascii=False)
    ensure_stopped(exe)
    stored = False
    try:
        if old_secret is not None:
            store(tool, encoded)
            stored = True
        write(path, encoded)
        if read(path) != encoded or (stored and keyring()[1] != encoded):
            raise ValueError("AGY 凭据回读与目标账号不符")
        check = run([exe, "login", "--status"], 8)
        email = re.search(r"^Signed in as (\S+)", check.stdout, re.MULTILINE)
        if check.returncode != 2 and (check.returncode != 0 or email is None
                                      or email[1].lower() != credential["id_token_email"].lower()):
            raise ValueError("AGY 未确认目标账号")
    except Exception as error:
        failures = []
        try:
            current = read(path)
            if current == encoded:
                write(path, previous)
            elif current != previous:
                raise ValueError("AGY 登录文件已被其他进程改写")
        except (OSError, ValueError) as failure:
            failures.append(failure)
        if stored:
            try:
                current_secret = keyring()[1]
                if current_secret == encoded:
                    store(tool, old_secret)
                elif current_secret != old_secret:
                    raise ValueError("AGY 系统凭据已被其他进程改写")
            except (OSError, ValueError, subprocess.SubprocessError) as failure:
                failures.append(failure)
        if failures:
            raise ValueError("WSL 切号失败，凭据恢复未完成，请在该发行版中检查登录状态") from failures[0]
        raise error


def quota(exe, payload):
    with tempfile.TemporaryDirectory(prefix="desko-agy-") as name:
        root = pathlib.Path(name)
        gemini = root / ".gemini"
        write(gemini / TOKEN, json.dumps(payload["credential"]))
        write(gemini / "antigravity-cli/installation_id", payload["id"])
        env = dict(ENV, HOME=name, USERPROFILE=name, GEMINI_HOME=str(gemini),
                   TMPDIR=name, AGY_CLI_FORCE_FILE_TOKEN_STORAGE="1")
        result = run([exe, "usage", "--json"], 30, env=env, cwd=name)
        if result.returncode:
            detail = result.stderr.lower()
            if "validation_required" in detail or "verification required" in detail:
                raise ValueError("Google 要求验证此账号，请在 AGY 中完成验证后刷新")
            if "invalid_grant" in detail or "not authenticated" in detail:
                raise ValueError("AGY 登录已失效，请重新授权账号")
            if "eof" in detail or "deadline exceeded" in detail:
                raise ValueError("AGY 与 Google 的连接中断，请检查目标环境的网络后重试")
            raise ValueError("AGY 额度查询失败，请检查 CLI 版本、账号和网络")
        log = read(gemini / "antigravity-cli/cli.log") or ""
        identities = re.findall(r"applyAuthResult: email=([^\s,]+)", log)
        if not identities or identities[-1].lower() != payload["credential"]["id_token_email"].lower():
            raise ValueError("AGY 返回额度的账号与所选账号不符")
        if "Using file-based token storage" not in log:
            raise ValueError("AGY 未使用隔离的账号凭据")
        credential = json.loads(read(gemini / TOKEN))
        credential["id_token_email"] = payload["credential"]["id_token_email"]
        return {"usage": json.loads(result.stdout), "credential": credential}


def main():
    action = sys.argv[1]
    if action == "historyRoot":
        return {"path": str((GEMINI / "antigravity-cli").resolve())}
    exe = binary()
    if action == "status":
        _, secret = keyring()
        version = run([exe, "--version"], 8)
        return {"version": version.stdout.strip()[:100], "credential": json.loads(secret or read(GEMINI / TOKEN) or "null")}
    elif action == "stop":
        stop_sessions(exe)
        return {}
    elif action == "switch":
        switch(exe, json.load(sys.stdin))
        return {}
    elif action == "quota":
        return quota(exe, json.load(sys.stdin))
    raise ValueError("未知 AGY 操作")


if __name__ == "__main__":
    try:
        print(json.dumps(main(), ensure_ascii=False))
    except subprocess.TimeoutExpired:
        print(json.dumps({"error": "WSL AGY 操作超时"}, ensure_ascii=False))
    except (OSError, KeyError, TypeError, json.JSONDecodeError):
        print(json.dumps({"error": "无法读取或更新 WSL AGY 登录数据"}, ensure_ascii=False))
    except ValueError as error:
        print(json.dumps({"error": str(error)}, ensure_ascii=False))
