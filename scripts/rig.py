"""The app on an invisible display, with a mouse and a keyboard that nobody
touches. Nothing reaches the real desktop. Used by ui-test.py and
screenshots.py.

Needs Xvfb, libXtst, ImageMagick and dbus-run-session, and `cargo build` first.
"""
import ctypes, os, shutil, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WIDTH, HEIGHT = 1180, 860
CTRL, SHIFT, ENTER, ESC = 29, 42, 28, 1
LETTERS = {c: 16 + i for i, c in enumerate('qwertyuiop')} | {c: 30 + i for i, c in enumerate('asdfghjkl')} | {c: 44 + i for i, c in enumerate('zxcvbnm')}
KEYS = dict(z=44, s=31, w=17, l=38, a=30, delete=111, e=18, m=50, b=48, p=25, n=49, space=57)


def sample_pdf(pages=12, title="Chapter {}", lines=["Annotations are kept apart from the page, so the original never changes."] * 22):
    """A small PDF with some text on every page."""
    objects = ["<</Type/Catalog/Pages 2 0 R>>", None, "<</Type/Font/Subtype/Type1/BaseFont/Times-Roman>>"]
    kids = []
    for n in range(1, pages + 1):
        text = f"BT /F 26 Tf 72 700 Td ({title.format(n)}) Tj /F 13 Tf 0 -20 Td " + "".join(f"0 -22 Td ({l}) Tj " for l in lines) + "ET"
        objects.append(f"<</Length {len(text)}>>stream\n{text}\nendstream")
        objects.append(f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents {len(objects)} 0 R/Resources<</Font<</F 3 0 R>>>>>>")
        kids.append(f"{len(objects)} 0 R")
    objects[1] = f"<</Type/Pages/Count {pages}/Kids[{' '.join(kids)}]>>"
    out, offsets = b"%PDF-1.4\n", []
    for n, body in enumerate(objects, 1):
        offsets.append(len(out))
        out += f"{n} 0 obj\n{body}\nendobj\n".encode()
    table = "".join(f"{o:010} 00000 n \n" for o in offsets)
    return out + f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n{table}trailer<</Size {len(objects) + 1}/Root 1 0 R>>\nstartxref\n{len(out)}\n%%EOF\n".encode()


class App:
    """The app with a display and settings of its own. `box` can be given to
    start it again with the same settings."""
    count = 0

    def __init__(self, *files, theme="light", box=None):
        self.keep, self.box = box is not None, box or tempfile.mkdtemp()
        App.count += 1
        self.display = f":{100 + (os.getpid() * 4 + App.count) % 30000}"
        os.makedirs(self.box + "/run", mode=0o700, exist_ok=True)
        self.env = dict(
            os.environ, HOME=self.box, XDG_CONFIG_HOME=self.box, XDG_DATA_HOME=self.box, XDG_CACHE_HOME=self.box, XDG_RUNTIME_DIR=self.box + "/run",
            DISPLAY=self.display, GDK_BACKEND="x11", GSK_RENDERER="cairo", GTK_A11Y="none", GDK_DEBUG="no-portals",
            ADW_DISABLE_PORTAL="1", ADW_DEBUG_COLOR_SCHEME=f"prefer-{theme}", GIO_USE_VFS="local", GSETTINGS_BACKEND="memory")
        self.env.pop("WAYLAND_DISPLAY", None)
        self.files, self.running, self.log = files, [], open(self.box + "/log", "w+")

    def __enter__(self):
        self._start("Xvfb", self.display, "-screen", "0", f"{WIDTH}x{HEIGHT}x24", "-nolisten", "tcp")
        x11 = ctypes.CDLL("libX11.so.6")
        x11.XOpenDisplay.restype = ctypes.c_void_p
        self._x, self._test = x11, ctypes.CDLL("libXtst.so.6")
        self._d = ctypes.c_void_p(wait(lambda: x11.XOpenDisplay(self.display.encode()), "Xvfb"))
        self._start("dbus-run-session", "--", ROOT + "/target/debug/inkleaf", *self.files)
        time.sleep(3)
        return self

    def __exit__(self, *_):
        for p in reversed(self.running): p.terminate()
        for p in self.running:
            try: p.wait(3)
            except subprocess.TimeoutExpired: p.kill()
        if not self.keep: shutil.rmtree(self.box, ignore_errors=True)

    def _start(self, *command):
        self.running.append(subprocess.Popen(command, env=self.env, cwd=self.box, stdout=self.log, stderr=self.log))

    def messages(self):
        self.log.flush()
        return open(self.log.name).read()

    def move(self, x, y):
        self._test.XTestFakeMotionEvent(self._d, -1, int(x), int(y), 0); self._x.XFlush(self._d); time.sleep(.015)

    def button(self, number, down):
        self._test.XTestFakeButtonEvent(self._d, number, down, 0); self._x.XFlush(self._d); time.sleep(.03)

    def click(self, x, y, number=1):
        self.move(x, y); time.sleep(.05); self.button(number, 1); self.button(number, 0); time.sleep(.12)

    def drag(self, *points, steps=12):
        self.move(*points[0]); self.button(1, 1)
        for (x, y), (x2, y2) in zip(points, points[1:]):
            for i in range(1, steps + 1): self.move(x + (x2 - x) * i / steps, y + (y2 - y) * i / steps)
        self.button(1, 0); time.sleep(.2)

    def key(self, code, down):
        self._test.XTestFakeKeyEvent(self._d, code + 8, down, 0); self._x.XFlush(self._d); time.sleep(.02)

    def keys(self, *codes):
        """Holds Linux key codes together, then lets go."""
        for c in codes: self.key(c, 1)
        for c in reversed(codes): self.key(c, 0)
        time.sleep(.3)

    def shot(self, path):
        subprocess.run(["import", "-window", "root", path], env=self.env, check=True)


def wait(ready, what, seconds=10):
    end = time.time() + seconds
    while time.time() < end:
        if result := ready(): return result
        time.sleep(.1)
    sys.exit(f"{what} did not get ready")
