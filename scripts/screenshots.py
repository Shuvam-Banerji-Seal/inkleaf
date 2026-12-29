#!/usr/bin/env python3
"""Takes the pictures in docs/screenshots. See rig.py for what it needs.

Usage: scripts/screenshots.py [names]
"""
import math, os, shutil, subprocess, sys, tempfile, time
import rig
from rig import CTRL, ENTER, ESC, KEYS, LETTERS, App, sample_pdf

rig.WIDTH, rig.HEIGHT = 1280, 900
FOLDER = os.path.join(rig.ROOT, "docs/screenshots")
# With the panel on the right open and the pen picked.
PENS = [(599 + 35 * i, 86) for i in range(9)]
COLORS = [(353 + 35 * i, 122) for i in range(8)]
WIDTHS = [(680 + 35 * i, 122) for i in range(5)]
BLACK, GREY, RED, ORANGE, GREEN, BLUE, PURPLE, WHITE = range(8)
PAPER, FLOWCHART, OUTSIDE = (616, 862), (1063, 346), (930, 800)
# From "Alice's Adventures in Wonderland" by Lewis Carroll, 1865.
ALICE = """Alice was beginning to get very tired of sitting by her sister on the bank,
and of having nothing to do: once or twice she had peeped into the book
her sister was reading, but it had no pictures or conversations in it,
"and what is the use of a book," thought Alice "without pictures or
conversations?"

So she was considering in her own mind, as well as she could, for the hot
day made her feel very sleepy and stupid, whether the pleasure of making
a daisy-chain would be worth the trouble of getting up and picking the
daisies, when suddenly a White Rabbit with pink eyes ran close by her.

There was nothing so very remarkable in that; nor did Alice think it so
very much out of the way to hear the Rabbit say to itself, "Oh dear! Oh
dear! I shall be late!" But when the Rabbit actually took a watch out of
its waistcoat-pocket, and looked at it, and then hurried on, Alice started
to her feet, for it flashed across her mind that she had never before seen
a rabbit with either a waistcoat-pocket, or a watch to take out of it, and
burning with curiosity, she ran across the field after it.""".splitlines()


def curve(f, steps=60):
    return [f(i / steps) for i in range(steps + 1)]

def pick(app, pen, color, width):
    app.click(*PENS[pen]); app.click(*COLORS[color]); app.click(*WIDTHS[width])

def notebook(app):
    app.keys(CTRL, KEYS["n"]); time.sleep(.8); app.keys(ENTER); time.sleep(1.2)


def sketch(app):
    notebook(app)
    for color, y, waves in ((BLUE, 700, 4), (GREEN, 742, 3)):
        pick(app, 8, color, 3)
        for k in range(waves):
            hill = 70 if color == BLUE else 8
            app.drag(*curve(lambda t: (330 + t * 210, y - k * 13 - hill * math.exp(-((t - .5) * 4) ** 2))), steps=1)
    pick(app, 3, BLACK, 2); app.drag(*curve(lambda t: (330 + t * 210, 642 - 70 * math.exp(-((t - .5) * 4) ** 2))), steps=1)
    pick(app, 1, BLACK, 1); app.keys(LETTERS["r"]); app.click(*COLORS[BLACK]); app.drag((318, 545), (552, 768))
    app.keys(LETTERS["l"]); app.drag((600, 710), (920, 710)); app.drag((620, 730), (620, 480))
    app.keys(LETTERS["w"]); app.click(*COLORS[RED]); app.drag((800, 420), (730, 500))
    app.keys(KEYS["b"]); pick(app, 3, BLUE, 2); app.drag(*curve(lambda t: (622 + t * 290, 610 - 90 * math.sin(t * 2 * math.pi))), steps=1)
    pick(app, 5, RED, 3); app.drag(*curve(lambda t: (622 + t * 290, 610 - 90 * math.cos(t * 2 * math.pi))), steps=1)
    pick(app, 5, BLACK, 2)
    for k in range(9): app.drag(*curve(lambda t: (330 + k * 27 + t * 24, 300 + 20 * math.sin(t * 6.3 + k)), 24), steps=1)
    app.keys(KEYS["m"]); app.drag((325, 340), (575, 340))
    app.keys(KEYS["b"]); pick(app, 3, BLUE, 1); app.move(*OUTSIDE)

def diagram(app):
    notebook(app)
    app.keys(LETTERS["d"]); app.click(*COLORS[BLUE]); app.click(*WIDTHS[1]); app.click(*FLOWCHART); time.sleep(.5)
    app.click(610, 420)                                       # one box, to show its arrows
    app.move(*OUTSIDE)

def dark(app):
    app.click(*PAPER); time.sleep(1); app.click(980, 163); time.sleep(.8)
    app.keys(KEYS["m"]); app.drag((338, 407), (640, 407))
    app.keys(KEYS["b"]); app.click(*COLORS[ORANGE]); app.click(*WIDTHS[2])
    app.drag(*curve(lambda t: (540 + 56 * math.cos(t * 6.6 - 2), 619 + 15 * math.sin(t * 6.6 - 2))), steps=1)   # White Rabbit
    app.drag(*curve(lambda t: (690 + t * 95, 684 + 2.5 * math.sin(t * 40))), steps=1)                              # Oh dear! Oh
    app.move(*OUTSIDE)

def paper(app):
    app.keys(CTRL, KEYS["n"]); time.sleep(1.2)


SCENES = dict(
    sketch=(sketch, "dotted 5 false #a9bbd3 #fbf5e4", False),
    diagram=(diagram, "squared 5 false #dfe6ee #ffffff", False),
    dark=(dark, "squared 5 false #3a4250 #2b2f36", True),
    paper=(paper, "ruled 7 true #a9bbd3 #fbf5e4", False),
)


def take(name):
    scene, paper, book = SCENES[name]
    folder = tempfile.mkdtemp()
    file = folder + "/alice.pdf"
    text = [l.replace("(", "\\(").replace(")", "\\)") for l in ALICE]
    with open(file, "wb") as f: f.write(sample_pdf(6, "Down the Rabbit-Hole", text))
    app = App(*[file] * book, theme="dark" if book else "light")
    # The simplest renderer gets large shadows wrong.
    app.env.update(GSK_RENDERER="gl", LIBGL_ALWAYS_SOFTWARE="1")
    os.makedirs(app.box + "/inkleaf")
    with open(app.box + "/inkleaf/settings.ini", "w") as f:
        f.write(f"[Inkleaf]\nwidth={rig.WIDTH}\nheight={rig.HEIGHT}\npanel=true\npaper={paper}\n")
    os.makedirs(FOLDER, exist_ok=True)
    with app:
        scene(app); time.sleep(.6)
        app.shot(f"{FOLDER}/{name}.png")
    subprocess.run(["magick", f"{FOLDER}/{name}.png", "-shave", "5x5", "-strip", "-define", "png:compression-level=9", f"{FOLDER}/{name}.png"], check=True)
    shutil.rmtree(folder)


if __name__ == "__main__":
    if len(sys.argv) == 2: take(sys.argv[1])
    else:
        names = sys.argv[1:] or list(SCENES)
        # Each has a display of its own, so they can run at the same time.
        running = [subprocess.Popen([sys.executable, __file__, name]) for name in names]
        sys.exit(any([p.wait() for p in running]))
