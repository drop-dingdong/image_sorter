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
    window = xdo("search", "--sync", "--onlyvisible", "--all", "--pid", str(app.pid),
                 "--name", "^Image Sorter$").splitlines()[0]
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
        with subprocess.Popen([Path(sys.argv[1]).resolve()], cwd=tmp, env=env) as editor:
            try:
                check(editor, Path(tmp))
            finally:
                editor.terminate()
