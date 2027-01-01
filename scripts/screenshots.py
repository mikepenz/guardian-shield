#!/usr/bin/env python3
"""Takes the screenshots of the README and the website from the preview build of the app.

The preview build shows every screen with made-up data (`npm run build -- --mode preview` in `app/`, or run
`scripts/screenshots.sh`, which does both). This script serves it, drives a headless Chrome over the DevTools
protocol, and writes one light and one dark PNG per screen. It needs only Python 3 and Chrome.

Usage: python3 -I scripts/screenshots.py [output folder]     (default: site/art)
       CHROME=/path/to/chrome overrides the browser.
"""
import base64, functools, http.server, json, os, shutil, socket, struct, subprocess, sys, tempfile, threading, time, urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "app" / "dist-preview"
OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "site" / "art"
CHROME = os.environ.get("CHROME") or next(
    (p for p in ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", shutil.which("google-chrome") or "", shutil.which("chromium") or ""] if p and os.path.exists(p)), None)

# name, address inside the preview, window size in points, and the buttons to press first (by how their words start)
SHOTS = [
    ("overview", "#overview", (1280, 820)),
    ("approvals", "#approvals", (1280, 820)),
    ("packages", "#packages", (1280, 820)),
    ("this-mac", "#mac", (1280, 820)),
    ("news", "#news", (1280, 820)),
    ("secrets", "#secrets", (1280, 820), "Look for secrets"),
    ("github", "#github", (1280, 820), "List my repositories", "Select all", "Check "),
    ("menu-bar", "#menu", (380, 340)),
]
SCHEMES = ["light", "dark"]


class Socket:
    """The smallest WebSocket client that DevTools needs: text frames, masked on the way out."""
    def __init__(self, url):
        rest = url.removeprefix("ws://"); hostport, path = rest.split("/", 1); host, port = hostport.split(":")
        self.s = socket.create_connection((host, int(port)))
        key = base64.b64encode(os.urandom(16)).decode()
        self.s.sendall((f"GET /{path} HTTP/1.1\r\nHost: {hostport}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                        f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head: head += self.s.recv(1)
        assert b" 101 " in head.split(b"\r\n")[0], head
        self.n = 0

    def send(self, obj):
        data = json.dumps(obj).encode(); mask = os.urandom(4); n = len(data)
        head = bytes([0x81]) + (bytes([0x80 | n]) if n < 126 else bytes([0x80 | 126]) + struct.pack(">H", n) if n < 65536 else bytes([0x80 | 127]) + struct.pack(">Q", n))
        self.s.sendall(head + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def read(self, n):
        buf = b""
        while len(buf) < n:
            chunk = self.s.recv(n - len(buf))
            if not chunk: raise EOFError
            buf += chunk
        return buf

    def frame(self):
        message = b""
        while True:
            b1, b2 = self.read(2); n = b2 & 0x7F
            if n == 126: n = struct.unpack(">H", self.read(2))[0]
            elif n == 127: n = struct.unpack(">Q", self.read(8))[0]
            message += self.read(n)
            if b1 & 0x80: return message  # the last piece

    def call(self, method, **params):
        self.n += 1; me = self.n
        self.send({"id": me, "method": method, "params": params})
        while True:
            m = json.loads(self.frame())
            if m.get("id") == me:
                if "error" in m: raise RuntimeError(f"{method}: {m['error']}")
                return m["result"]


def main():
    if not (DIST / "index.html").exists(): sys.exit("No preview build. Run scripts/screenshots.sh, or build with `vite build --mode preview` in app/.")
    if not CHROME: sys.exit("Chrome was not found. Set CHROME to its path.")
    OUT.mkdir(parents=True, exist_ok=True)
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args): pass
    handler = functools.partial(Quiet, directory=str(DIST))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}/"
    with socket.socket() as probe: probe.bind(("127.0.0.1", 0)); port = probe.getsockname()[1]
    profile = tempfile.mkdtemp(prefix="guardian-shots-")
    chrome = subprocess.Popen([CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check",
                               f"--remote-debugging-port={port}", f"--user-data-dir={profile}", "about:blank"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try: pages = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list")); break
            except OSError: time.sleep(0.1)
        ws = Socket(next(p for p in pages if p["type"] == "page")["webSocketDebuggerUrl"])
        ws.call("Page.enable")
        for name, address, (w, h), *presses in SHOTS:
            for scheme in SCHEMES:
                ws.call("Emulation.setDeviceMetricsOverride", width=w, height=h, deviceScaleFactor=2, mobile=False)
                ws.call("Emulation.setEmulatedMedia", features=[{"name": "prefers-color-scheme", "value": scheme}, {"name": "prefers-reduced-motion", "value": "reduce"}])
                ws.call("Page.navigate", url="about:blank")
                ws.call("Storage.clearDataForOrigin", origin=base.rstrip("/"), storageTypes="local_storage")  # each picture starts as a new app
                ws.call("Page.navigate", url=f"{base}{address}")
                time.sleep(1.5)  # the sample data answers at once, but fonts and the first paint need a moment
                for words in presses:
                    pressed = ws.call("Runtime.evaluate", returnByValue=True, expression=
                        f"(() => {{ const b = [...document.querySelectorAll('button')].find((b) => b.textContent.trim().startsWith({json.dumps(words)})); b?.click(); return !!b; }})()")
                    if not pressed["result"]["value"]: sys.exit(f"{name}: no button starts with {words!r}")
                    time.sleep(2.5)  # the sample answers come one after another
                png = ws.call("Page.captureScreenshot", format="png")["data"]
                target = OUT / f"{name}-{scheme}.png"
                target.write_bytes(base64.b64decode(png))
                print(f"{target.relative_to(ROOT) if target.is_relative_to(ROOT) else target}")
    finally:
        chrome.terminate(); server.shutdown(); shutil.rmtree(profile, ignore_errors=True)


main()
