#!/usr/bin/env python3
"""Puts the README demo together: the terminal above tandem's window, with the cursor.

    scripts/demo/compose.py <take dir> <out.mp4> [--fps 15]

Reads what scripts/demo/record.sh left in <take dir>: `tandem.mov` and its start
time in `tandem.start`, `terminal.jsonl` and `cursor.json`. Renders the terminal
from its bytes, masks the rows Claude Code drew before the prompt (its banner
names the account's plan), and draws the human's cursor in ink where the human
script sent each move. The clip runs from just before the prompt is typed to the
human's last point. Needs `pyte` and `Pillow`: run it with the venv record.sh makes.
"""

import argparse
import base64
import bisect
import json
import pathlib
import subprocess

import pyte
from PIL import Image, ImageDraw, ImageFont

WIDTH = 1280
# Brand ink (dark) tokens, docs/brand.md.
PAPER = (0x1A, 0x19, 0x17)
RULE = (0x3A, 0x38, 0x33)
INK = (0xF2, 0xEE, 0xE6)
INK_3 = (0x7E, 0x78, 0x6F)
FONT = "/System/Library/Fonts/Menlo.ttc"
# Symbols Claude Code draws that no system mono font has, drawn as the nearest one that does.
STAND_IN = {"\u23fa": "\u25cf", "\u23f5": "\u25b8", "\u23bf": "\u2514"}
FONT_SIZE = 17
LINE = 23
PAD_X, PAD_Y = 22, 14
# Named ANSI colors, toned for charcoal.
NAMED = {
    "black": (0x3A, 0x38, 0x33), "red": (0xE8, 0x8A, 0x7A), "green": (0xA3, 0xD6, 0x9B),
    "brown": (0xE6, 0xC0, 0x7B), "yellow": (0xE6, 0xC0, 0x7B), "blue": (0xA4, 0xB9, 0xFF),
    "magenta": (0xD6, 0xA9, 0xEC), "cyan": (0x9B, 0xD4, 0xD6), "white": INK,
}


def color(value, default):
    if value == "default":
        return default
    if len(value) == 6 and all(c in "0123456789abcdefABCDEF" for c in value):
        return tuple(int(value[i : i + 2], 16) for i in (0, 2, 4))
    name = value.replace("bright", "")
    if value == "brightblack":
        return INK_3
    return NAMED.get(name, default)


class Terminal:
    """The terminal's screen at any time, from its recorded bytes."""

    def __init__(self, path):
        lines = path.read_text().splitlines()
        head = json.loads(lines[0])
        self.cols, self.rows, self.go = head["cols"], head["rows"], head["go"]
        self.chunks = [json.loads(l) for l in lines[1:]]
        self.times = [c[0] for c in self.chunks]
        self.screen = pyte.Screen(self.cols, self.rows)
        self.stream = pyte.ByteStream(self.screen)
        self.fed = 0
        self.font = ImageFont.truetype(FONT, FONT_SIZE)
        self.cell = self.font.getlength("M")
        self.height = self.rows * LINE + 2 * PAD_Y
        # Everything above the input box when the prompt starts is the banner.
        self.advance(self.go)
        self.banner = set()
        for row in self.screen.display:
            if row.strip().startswith("─"):
                break
            if row.strip():
                self.banner.add(row.rstrip())

    def advance(self, t):
        end = bisect.bisect_right(self.times, t)
        while self.fed < end:
            self.stream.feed(base64.b64decode(self.chunks[self.fed][1]))
            self.fed += 1

    def render(self, t):
        self.advance(t)
        img = Image.new("RGB", (WIDTH, self.height), PAPER)
        draw = ImageDraw.Draw(img)
        for y in range(self.rows):
            if self.screen.display[y].rstrip() in self.banner:
                continue
            line = self.screen.buffer[y]
            top = PAD_Y + y * LINE
            for x in range(self.cols):
                ch = line[x]
                fg, bg = color(ch.fg, INK), color(ch.bg, PAPER)
                if ch.reverse:
                    fg, bg = bg, fg
                left = PAD_X + x * self.cell
                if bg != PAPER:
                    draw.rectangle([left, top, left + self.cell, top + LINE], fill=bg)
                if ch.data.strip():
                    glyph = STAND_IN.get(ch.data, ch.data)
                    draw.text((left, top + 3), glyph, font=self.font, fill=fg)
        draw.line([(0, self.height - 1), (WIDTH, self.height - 1)], fill=RULE, width=1)
        return img


def cursor_sprite(scale):
    """A plain arrow in ink with a charcoal edge, as macOS draws it."""
    pts = [(0, 0), (0, 17), (4.2, 13.2), (7, 19.5), (9.6, 18.4), (6.9, 12.3), (12.2, 12.3)]
    s = 4
    size = (int(16 * scale * s), int(23 * scale * s))
    img = Image.new("RGBA", size, (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    poly = [(1.5 * s + x * scale * s, 1.5 * s + y * scale * s) for x, y in pts]
    d.polygon(poly, fill=INK + (255,), outline=PAPER + (255,), width=int(1.3 * s))
    return img.resize((size[0] // s, size[1] // s), Image.LANCZOS)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("take", type=pathlib.Path)
    p.add_argument("out")
    p.add_argument("--fps", type=int, default=15)
    args = p.parse_args()

    term = Terminal(args.take / "terminal.jsonl")
    track = json.loads((args.take / "cursor.json").read_text())
    track_t = [pt[0] for pt in track]
    mov_start = int((args.take / "tandem.start").read_text().split()[-1])
    start = term.go - 500
    end = track[-1][0]
    frames = int((end - start) / 1000 * args.fps)

    probe = subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v", "-show_entries", "stream=width,height", "-of", "csv=p=0", str(args.take / "tandem.mov")],
        capture_output=True, text=True, check=True,
    ).stdout.strip().split(",")
    win_w, win_h = int(probe[0]), int(probe[1])
    scale = WIDTH / win_w
    tan_h = round(win_h * scale)
    # Window points to canvas pixels. The capture is at 2 pixels a point.
    pt = WIDTH / (win_w / 2)
    canvas_h = term.height + tan_h
    canvas_h += canvas_h % 2

    decode = subprocess.Popen(
        ["ffmpeg", "-v", "error", "-ss", f"{(start - mov_start) / 1000:.3f}", "-i", str(args.take / "tandem.mov"),
         "-vf", f"fps={args.fps},scale={WIDTH}:{tan_h}:flags=lanczos", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        stdout=subprocess.PIPE,
    )
    encode = subprocess.Popen(
        ["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{WIDTH}x{canvas_h}", "-r", str(args.fps), "-i", "-",
         "-c:v", "libx264", "-crf", "16", "-preset", "slow", "-pix_fmt", "yuv420p", "-movflags", "+faststart", args.out],
        stdin=subprocess.PIPE,
    )
    sprite = cursor_sprite(pt)
    last = None
    for i in range(frames):
        raw = decode.stdout.read(WIDTH * tan_h * 3)
        if len(raw) < WIDTH * tan_h * 3:
            raw = last
        if raw is None:
            break
        last = raw
        t = start + i * 1000 / args.fps
        canvas = Image.new("RGB", (WIDTH, canvas_h), PAPER)
        canvas.paste(term.render(max(t, term.go)), (0, 0))
        canvas.paste(Image.frombytes("RGB", (WIDTH, tan_h), raw), (0, term.height))
        # The cursor, eased between the human script's points.
        k = bisect.bisect_right(track_t, t)
        if 0 < k < len(track):
            a, b = track[k - 1], track[k]
            f = (t - a[0]) / max(1, b[0] - a[0])
            x, y = a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f
        else:
            x, y = track[0][1:3] if k == 0 else track[-1][1:3]
        cx, cy = x * pt, term.height + y * pt
        # A press shows as a small ring in ink for a moment. Never the accent: it's the human.
        pressed = [q[0] for q in track if q[3] and 0 <= t - q[0] < 260]
        if pressed:
            r = 11 * pt * (0.7 + 0.3 * (t - pressed[0]) / 260)
            ImageDraw.Draw(canvas).ellipse([cx - r, cy - r, cx + r, cy + r], outline=INK, width=2)
        canvas.paste(sprite, (int(cx - 1.5), int(cy - 1.5)), sprite)
        encode.stdin.write(canvas.tobytes())
    encode.stdin.close()
    encode.wait()
    decode.kill()
    print(f"{args.out}: {frames} frames, {WIDTH}x{canvas_h}")


if __name__ == "__main__":
    main()
