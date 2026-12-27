"""Run under xvfb-run. Open a real folder and verify that Ctrl+S writes the order."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time
import zlib


def png_chunk(tag, data):
    crc = struct.pack(">I", zlib.crc32(tag + data))
    return struct.pack(">I", len(data)) + tag + data + crc


def xdo(*args):
    return subprocess.check_output(["xdotool", *args], text=True, timeout=15).strip()


def wait_for_window(app):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if app.poll() is not None:
            raise RuntimeError(f"Editor exited before mapping a window: {app.returncode}")
        try:
            windows = xdo("search", "--onlyvisible", "--name", "^Image Sorter$")
        except subprocess.CalledProcessError as error:
            if error.returncode != 1:  # xdotool returns 1 for no match.
                raise
        else:
            for window in windows.splitlines():
                if xdo("getwindowpid", window) == str(app.pid):
                    return window
        time.sleep(0.1)
    raise TimeoutError("No visible Image Sorter window for the launched process")


def check(app, root):
    name = "中文 图片.png"
    album = root / "test album"
    album.mkdir()
    (album / name).write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
        + png_chunk(b"IDAT", zlib.compress(b"\0\xff\0\0"))
        + png_chunk(b"IEND", b"")
    )
    window = wait_for_window(app)
    xdo("windowfocus", "--sync", window)
    time.sleep(0.3)  # Allow the first layout pass before typing.
    xdo("key", "ctrl+l")
    xdo("type", "--delay", "30", "test album")
    xdo("key", "Return")
    record = album / ".image_sorter.json"
    for _ in range(50):
        time.sleep(0.2)
        if app.poll() is not None:
            raise RuntimeError(f"Unexpected exit: {app.returncode}")
        if record.exists():
            order = json.loads(record.read_text(encoding="utf-8"))
            assert order["pending"] == [name], order
            return
        xdo("key", "ctrl+s")
    raise TimeoutError("The X11 editor did not save the opened folder")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, XDG_CONFIG_HOME=tmp, XDG_CACHE_HOME=tmp, LIBGL_ALWAYS_SOFTWARE="1")
        env.pop("WAYLAND_DISPLAY", None)
        env.pop("WAYLAND_SOCKET", None)
        log = Path(tmp) / "editor.log"
        with log.open("wb") as stderr, subprocess.Popen(
            [Path(sys.argv[1]).resolve()], cwd=tmp, env=env, stderr=stderr
        ) as editor:
            try:
                check(editor, Path(tmp))
            except Exception as error:
                details = log.read_text(errors="replace").strip()
                if os.environ.get("GITHUB_ACTIONS"):
                    message = f"{error} {details[:800]}"
                    escaped = message.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
                    print(f"::error::{escaped}", flush=True)
                else:
                    print(details, file=sys.stderr)
                raise
            finally:
                editor.terminate()
