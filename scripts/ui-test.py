#!/usr/bin/env python3
"""Uses the app on invisible displays and checks what it saves. See rig.py for
what it needs.

Usage: scripts/ui-test.py [folder for pictures]
"""
import os, re, shutil, subprocess, sys, tempfile, time
from rig import CTRL, ENTER, ESC, KEYS, LETTERS, SHIFT, App, sample_pdf, wait

# Where things are in a window of the usual size, with the pen picked.
PENS = [(694 + 35 * i, 86) for i in range(9)]
COLORS = [(448 + 35 * i, 122) for i in range(8)]
WIDTHS = [(775 + 35 * i, 122) for i in range(5)]
# With the diagram tool picked: a connector, and then the boxes.
PARTS = [(693 + 35 * i, 86) for i in range(9)]
PREVIOUS, PAPER = (475, 822), (706, 822)
CLOSE = (1152, 28)
INK = b"/Subtype/Ink"


class Session:
    """One use of the app from start to end, with its checks."""

    def __init__(self, name, pictures):
        self.name, self.pictures, self.failed = name, pictures, 0
        self.folder = tempfile.mkdtemp()
        self.source, self.target = self.folder + "/book.pdf", self.folder + "/book-annotated.pdf"
        self.original = sample_pdf()
        with open(self.source, "wb") as f: f.write(self.original)

    def check(self, what, ok):
        self.failed += not ok
        print("ok  " if ok else "FAIL", f"{self.name}: {what}", flush=True)

    def shot(self, app, name):
        if self.pictures: app.shot(f"{self.pictures}/{name}.png")

    def save(self, app, path=None, ask=False):
        """Saves with Ctrl+S, answers the file dialog if there will be one, and
        returns the file."""
        path = path or self.target
        before = os.stat(path).st_mtime_ns if os.path.exists(path) else None
        app.keys(CTRL, KEYS["s"])
        if ask:
            time.sleep(1.2); app.keys(ENTER)
        wait(lambda: os.path.exists(path) and os.stat(path).st_mtime_ns != before, path)
        time.sleep(.15)
        return open(path, "rb").read()

    def quiet(self, app):
        # GDK itself complains about its timing on a display without a monitor.
        lines = [l for l in app.messages().splitlines() if re.search("CRITICAL|WARNING|panicked", l) and "gdk_frame_timings" not in l]
        self.check("no warnings in the log", not lines)
        if lines: print(app.messages())


def drawing(t):
    x, y, check = 700, 420, t.check
    with App(t.source) as app:
        app.drag((x, y), (x + 80, y - 60), (x + 160, y))
        app.keys(KEYS["m"]); app.drag((x - 100, y + 60), (x + 200, y + 60))
        t.shot(app, "drawn")
        data = t.save(app, ask=True)
        check("the original is untouched", open(t.source, "rb").read() == t.original)
        check("the new file starts with the original", data.startswith(t.original) and len(data) > len(t.original))
        check("pen and marker are saved", data.count(INK) == 2 and data.count(b"/BM/Multiply") == 1)
        app.keys(CTRL, KEYS["z"])
        check("undo works after saving, and nothing is saved twice", t.save(app).count(INK) == 1)
        app.keys(CTRL, SHIFT, KEYS["z"])
        app.keys(KEYS["e"]); app.drag((x + 80, y - 120), (x + 80, y + 100), steps=3)
        check("redo, and a quick swipe erases both", t.save(app) == t.original)

        app.keys(KEYS["b"])
        app.key(KEYS["space"], 1); app.drag((x, y), (x, y - 200)); app.key(KEYS["space"], 0)
        app.click(x, y, 3); time.sleep(.3); t.shot(app, "palette"); app.keys(ESC); time.sleep(.3)
        check("panning and a right click leave no ink", t.save(app) == t.original)
        app.click(x, y)
        app.keys(KEYS["l"]); app.drag((x - 100, y + 80), (x + 200, y + 80))
        check("a dot and a line", t.save(app).count(INK) == 2)
        app.keys(KEYS["e"]); app.keys(KEYS["e"]); t.shot(app, "eraser")
        app.drag((x, y + 60), (x, y + 100), (x + 100, y + 100), (x + 100, y + 60))
        check("the other eraser cuts the line in three", t.save(app).count(INK) == 4)
        app.keys(CTRL, KEYS["z"])
        check("one undo takes back the whole sweep", t.save(app).count(INK) == 2)

        # Around the line, but not the dot.
        app.keys(KEYS["s"]); app.drag((x - 130, y + 50), (x + 230, y + 50), (x + 230, y + 110), (x - 130, y + 110), (x - 130, y + 55)); t.shot(app, "lasso")
        app.keys(CTRL, 32)
        check("the lasso picks one, which can be duplicated", t.save(app).count(INK) == 3)
        before = t.save(app)
        app.drag((x + 60, y + 95), (x + 60, y + 195)); app.click(x - 300, y + 300)
        check("dragging moves it", t.save(app) != before)
        app.keys(CTRL, KEYS["a"]); app.keys(KEYS["delete"])
        check("everything on the page can be deleted", t.save(app) == t.original)

        # A rough box, held still at its end.
        app.keys(KEYS["b"]); app.move(x - 100, y); app.button(1, 1)
        for x2, y2 in [(x + 40, y + 3), (x + 140, y), (x + 142, y + 60), (x + 139, y + 120), (x, y + 118), (x - 98, y + 121), (x - 101, y + 60), (x - 99, y + 6)]:
            app.move(x2, y2)
        time.sleep(.8); t.shot(app, "tidy"); app.button(1, 0); time.sleep(.2)
        path = re.search(rb"/InkList\[\[([^\]]*)", t.save(app))
        check("a rough box becomes a clean one", path and len(path[1].split()) == 10)
        t.quiet(app)


def reopening(t):
    x, y, check = 700, 420, t.check
    box = tempfile.mkdtemp()
    with App(t.source, box=box) as app:
        # Every pen, colour and width, and then the ones that stay.
        for spot in PENS + COLORS + WIDTHS: app.click(*spot)
        app.click(35, 714); app.click(*PENS[1]); app.click(*COLORS[2]); app.click(*WIDTHS[3])
        app.drag((x, y), (x + 90, y))
        app.keys(CTRL, SHIFT, KEYS["n"]); time.sleep(.8)
        data = t.save(app, ask=True)
        check("the picked colour is in the file", b"0.827 0.133 0.165" in data)
        check("a page can be added to any PDF", data.startswith(t.original) and b"/Count 13" in data[len(t.original):])
        app.drag((x, y + 40), (x + 90, y + 40))
        app.keys(CTRL, KEYS["w"]); time.sleep(.5); t.shot(app, "closing"); app.keys(ESC); time.sleep(.4)
        check("closing asks first, and can be called off", t.save(app).count(INK) == 2)
        app.click(*CLOSE)
        app.running[-1].wait(5)
        t.quiet(app)
    settings = open(box + "/inkleaf/settings.ini").read()
    check("the pen, the window and the file are remembered", "pen=technical" in settings and "width=" in settings and t.target in settings)

    with App(box=box) as app:
        t.shot(app, "recent")
        app.click(590, 622); time.sleep(1.5); t.shot(app, "reopened")
        app.drag((x, y - 100), (x + 90, y - 100))
        data = t.save(app)
        check("a recent file opens with its ink, and saves without asking", data.count(INK) == 3)
        check("the pen is the same as before", data.count(b"/C[0.827 0.133 0.165]") == 3)
        app.keys(CTRL, KEYS["a"]); app.keys(KEYS["delete"])
        for _ in range(12): app.click(*PREVIOUS)
        time.sleep(.5); app.keys(CTRL, KEYS["a"]); app.keys(KEYS["delete"])
        check("ink from before can be erased", INK not in t.save(app))
        t.quiet(app)
    shutil.rmtree(box, ignore_errors=True)


def notebook(t):
    x, y, check = 700, 420, t.check
    with App() as app:
        t.shot(app, "start")
        app.keys(CTRL, KEYS["n"]); time.sleep(.8); t.shot(app, "paper")
        app.keys(ENTER); time.sleep(1.2)
        app.drag((x, y), (x + 80, y - 60), (x + 160, y)); time.sleep(.6)
        app.keys(66); time.sleep(.6); t.shot(app, "panel"); app.keys(66); time.sleep(.5)
        path = app.box + "/Notebook.pdf"
        data = t.save(app, path, ask=True)
        check("a notebook grows by itself", b"/Count 2" in data and data.count(INK) == 1)
        check("and keeps its paper in mind", b"/InkleafPaper" in data and b"/Pattern(ruled)" in data)
        t.quiet(app)


def diagram(t):
    check = t.check
    path = None

    def boxes(data): return data.count(b"/Kind(node)"), data.count(b"/Kind(connector)")
    def start(data): return re.search(rb"/From\[([^\]]*)", data)[1]

    with App() as app:
        path = app.box + "/Notebook.pdf"
        app.keys(CTRL, KEYS["n"]); time.sleep(.8); app.keys(ENTER); time.sleep(1.2)
        app.keys(LETTERS["d"]); app.drag((380, 260), (520, 320)); time.sleep(.4)
        for c in "ask": app.keys(LETTERS[c])
        app.keys(ENTER); time.sleep(.3)
        app.click(450, 352); time.sleep(.4)                    # the arrow below the box
        for c in "answer": app.keys(LETTERS[c])
        app.keys(ENTER); time.sleep(.3); t.shot(app, "diagram")
        first = t.save(app, path, ask=True)
        check("a box and the next one, connected and with text", boxes(first) == (2, 1) and b"/Text(ask)" in first and b"/Text(answer)" in first and b"/ToNode 2" in first)
        app.keys(LETTERS["s"]); app.drag((450, 275), (760, 300)); time.sleep(.2); t.shot(app, "moved")
        moved = t.save(app, path)
        check("the line follows a box that moves", start(moved) != start(first))
        app.keys(CTRL, KEYS["z"])
        check("and one undo puts both back", start(t.save(app, path)) == start(first))
        app.click(450, 275); app.keys(28); time.sleep(.3); app.keys(LETTERS["o"]); app.keys(LETTERS["k"]); app.keys(ENTER); time.sleep(.2)
        check("text can be changed", b"/Text(ok)" in t.save(app, path))
        app.keys(KEYS["delete"])
        check("a box takes its line along when it is deleted", boxes(t.save(app, path)) == (1, 0))
        t.quiet(app)


def paper(t):
    check = t.check
    with App(t.source) as app:
        app.click(*PAPER); time.sleep(1); t.shot(app, "change-paper")
        app.click(883, 672); app.click(915, 143); time.sleep(.8); t.shot(app, "dark")
        data = t.save(app, ask=True)
        check("a page of any PDF can get dark paper", data.startswith(t.original) and data.count(b"/Kind(sheet)") == 1 and b"/BM/Difference" in data)
        app.keys(CTRL, KEYS["z"])
        check("which can be undone", t.save(app) == t.original)
        app.click(*PAPER); time.sleep(1); app.click(951, 672); time.sleep(1); t.shot(app, "any-colour")
        app.click(86, 94); app.click(437, 287); time.sleep(.5); app.click(915, 143); time.sleep(.8)     # the third green, and Select
        check("the page can have any colour", b"/Sheet[51 209 122]" in t.save(app))
        app.click(*PAPER); time.sleep(1); app.click(800, 211); time.sleep(.5); app.keys(108); app.keys(108); app.keys(ENTER); time.sleep(.5)
        app.click(915, 143); time.sleep(.8)
        check("all pages at once", t.save(app).count(b"/Kind(sheet)") == 12)
        t.quiet(app)


def attach(t):
    check = t.check
    with App() as app:
        path = app.box + "/Notebook.pdf"
        app.keys(CTRL, KEYS["n"]); time.sleep(.8); app.keys(ENTER); time.sleep(1.2)
        app.keys(LETTERS["d"]); app.drag((380, 260), (520, 320)); time.sleep(.3); app.keys(ENTER); time.sleep(.2)
        app.click(*PARTS[2]); app.click(552, 290); time.sleep(.3); app.keys(ENTER); time.sleep(.2)
        data = t.save(app, path, ask=True)
        check("an arrow adds the shape that is picked", data.count(b"/Shape(process)") == 1 and data.count(b"/Shape(decision)") == 1 and data.count(b"/Kind(connector)") == 1)
        app.click(*PARTS[5]); app.click(450, 600); time.sleep(.3); app.keys(ENTER); time.sleep(.2)
        app.click(400, 275); time.sleep(.2)
        app.move(450, 352); app.button(1, 1)
        for y in range(360, 540, 12): app.move(450, y)
        time.sleep(.3); t.shot(app, "near"); app.button(1, 0); time.sleep(.3)
        data = t.save(app, path)
        check("a line that ends just short of a box attaches to it", data.count(b"/Kind(node)") == 3 and data.count(b"/Kind(connector)") == 2 and b"/ToNode 3" in data)
        app.click(566, 290); time.sleep(.2); t.shot(app, "line")
        app.drag((590, 290), (640, 450), (534, 600)); time.sleep(.3); t.shot(app, "attached")
        data = t.save(app, path)
        check("the end of a line can move to another box", data.count(b"/ToNode 3") == 2 and data.count(b"/ToNode 2") == 0)
        t.quiet(app)


SESSIONS = dict(drawing=drawing, reopening=reopening, notebook=notebook, diagram=diagram, attach=attach, paper=paper)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--session":
        t = Session(sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else None)
        SESSIONS[t.name](t)
        shutil.rmtree(t.folder)
        sys.exit(bool(t.failed))
    if len(sys.argv) > 1: os.makedirs(sys.argv[1], exist_ok=True)
    # Each has a display of its own, so they can run at the same time.
    running = [subprocess.Popen([sys.executable, __file__, "--session", name, *sys.argv[1:2]]) for name in SESSIONS]
    failed = sum(p.wait() != 0 for p in running)
    print("all good" if not failed else f"{failed} of {len(running)} sessions failed")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
