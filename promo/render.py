"""Run from promo/ after score.py. Requires macOS fonts and FFmpeg."""

from functools import lru_cache
from PIL import Image, ImageFont, ImageDraw
import cv2 as cv
import numpy as np
import subprocess
import sys

cv.setNumThreads(3)
W, H = 1920, 1080
white = (221, 239, 245)
orange = (42, 95, 255)
ink = (18, 15, 11)
rng = np.random.default_rng(41)
menu = cv.imread("inputs/coast.webp")
base = cv.imread("inputs/eagle.webp")


def sat(x):
    return min(1, max(0, x))


def ease(x):
    return 1 - (1 - sat(x)) ** 4


def blend(a, b, x):
    return cv.addWeighted(a, 1 - sat(x), b, sat(x), 0)


def crop(im, x, y, w):
    s = W / w
    return cv.warpAffine(
        im,
        np.float32([[s, 0, W / 2 - x * s], [0, s, H / 2 - y * s]]),
        (W, H),
        flags=cv.INTER_LINEAR,
    )


@lru_cache(None)
def glyph(s, h, spacing, mono):
    f = ImageFont.truetype(
        "/System/Library/Fonts/"
        + (
            "Supplemental/Georgia Bold.ttf"
            if mono == "press"
            else "Menlo.ttc"
            if mono
            else "Supplemental/Impact.ttf"
        ),
        h,
    )
    im = Image.new("L", (int(f.getlength(s) + len(s) * spacing + 60), h * 2))
    d = ImageDraw.Draw(im)
    x = 10
    for c in s:
        d.text((x, 0), c, 255, font=f)
        x += f.getlength(c) + spacing
    return np.array(im.crop(im.getbbox()))


def title(a, s, h, x, y, c=white, gap=0, mono=False, center=False, k=1, alpha=1):
    if k <= 0:
        return
    m = glyph(s, h, gap, mono)
    if k != 1:
        m = cv.resize(m, None, fx=k, fy=k)
    x = int(x - m.shape[1] / 2) if center else int(x)
    y = int(y)
    x1, y1 = max(x, 0), max(y, 0)
    x2, y2 = min(W, x + m.shape[1]), min(H, y + m.shape[0])
    if x2 <= x1 or y2 <= y1:
        return
    dst = a[y1:y2, x1:x2]
    mask = m[y1 - y : y2 - y, x1 - x : x2 - x]
    weight = cv.cvtColor(mask, cv.COLOR_GRAY2BGR)
    if alpha < 1:
        weight = cv.convertScaleAbs(weight, alpha=alpha)
    dst[:] = cv.add(
        cv.multiply(dst, cv.bitwise_not(weight), scale=1 / 255),
        cv.multiply(np.full_like(dst, c), weight, scale=1 / 255),
    )


def tag(a, s, x, y, c=white):
    title(a, s, 27, x, y, c, 4, True)


def line(a, x, y, r, b, c=orange, w=2):
    cv.line(a, (int(x), int(y)), (int(r), int(b)), c, w, cv.LINE_AA)


def grid(a, t):
    for i in range(-1, 17):
        x = int(i * 128 + 36 * t % 128)
        line(a, x, 0, x, H, (35, 31, 27), 1)
    for y in range(28, H, 128):
        line(a, 0, y, W, y, (35, 31, 27), 1)
    for x in range(64, W, 256):
        for y in range(28, H, 256):
            line(a, x - 5, y, x + 5, y, (94, 86, 77), 1)
            line(a, x, y - 5, x, y + 5, (94, 86, 77), 1)


def blank():
    return np.full((H, W, 3), ink, np.uint8)


# Orthographic globe. Rotate the geographic texture beneath a fixed light.
land = cv.imread("inputs/land.png", 0)
assert land.shape == (1800, 3600)
yy, xx = np.mgrid[-600:600, -600:600].astype("f") / 595
rr = xx * xx + yy * yy
zz = np.sqrt(np.maximum(0, 1 - rr))
theta = np.radians(30.0)
lat = np.degrees(
    np.arcsin(np.clip(zz * np.sin(theta) - yy * np.cos(theta), -1, 1))
).astype("f")
lon = np.degrees(np.arctan2(xx, zz * np.cos(theta) + yy * np.sin(theta))).astype("f")
ty = (lat + 90) * 10
tx = (lon + 180) * 10
light = np.clip(0.32 + 0.52 * zz - 0.26 * xx - 0.24 * yy, 0.14, 1)
paper = (184, 208, 223)
black = (26, 29, 30)
red = (33, 51, 189)
canvas = np.full((H, W, 3), paper, np.uint8)
night = blank()
grain = rng.integers(0, 11, (H + 100, W + 100), dtype=np.uint8)


def globe(a, angle, old, zoom):
    dx = tx + angle * 10
    landmass = cv.remap(land, dx, ty, cv.INTER_LINEAR, borderMode=cv.BORDER_WRAP)
    field = (landmass * 0.63 + 57) * light
    field[(np.abs(ty % 150 - 75) < 1.2) | (np.abs(dx % 150 - 75) < 1.2)] += 31
    field[::4, :] *= 0.73
    field[rr > 1] = 0
    g = np.uint8(np.minimum(field, 255))
    color = np.array(paper if old else ink)
    dest = np.array([12, 20, 21] if old else [211, 192, 137])
    lut = np.uint8(color + (dest - color) * np.arange(256)[:, None] / 255)
    sphere = cv.LUT(cv.cvtColor(g, cv.COLOR_GRAY2BGR), lut.reshape(256, 1, 3))
    radius = int(595 * zoom)
    cx, cy = 1620, 568
    mat = np.float32([[zoom, 0, cx - 600 * zoom], [0, zoom, cy - 600 * zoom]])
    cv.warpAffine(sphere, mat, (W, H), dst=a, borderMode=cv.BORDER_TRANSPARENT)
    for d in [0, 16, 65]:
        cv.circle(
            a,
            (cx, cy),
            radius + d,
            (135, 153, 170) if old else (62, 57, 46),
            1,
            cv.LINE_AA,
        )
    for i in range(0, 360, 2):
        angle = np.radians(i)
        c, s = np.cos(angle), np.sin(angle)
        r = radius + 26
        length = 20 if i % 10 == 0 else 7
        line(
            a,
            cx + r * c,
            cy + r * s,
            cx + (r + length) * c,
            cy + (r + length) * s,
            black if old else white,
            1,
        )


stories = [
    (
        4,
        "2002",
        "JANUARY  /  TERRORISM",
        ["Hamas claims", "responsibility for", "attack in Israel"],
        35,
    ),
    (
        8,
        "2002",
        "OCTOBER  /  DIPLOMACY",
        ["U.S. and China", "meet amid", "tensions"],
        110,
    ),
    (12, "2003", "MARCH  /  IRAQ", ["U.S.-led forces", "invade Iraq"], 44),
    (24, "2026", "UKRAINE", ["Power cuts", "spread across", "Ukraine"], 32),
    (28, "2026", "GAZA", ["Israel–Hamas", "ceasefire under", "strain"], 35),
    (32, "2026", "DIPLOMACY", ["U.S. and China", "meet amid", "tensions"], 110),
]


def news(t):
    j = max(i for i, row in enumerate(stories) if t >= row[0])
    start, year, slug, lines, angle = stories[j]
    p = t - start
    old = year == "2002" or year == "2003"
    a = canvas.copy() if old else night.copy()
    fg, accent = (black, red) if old else (white, orange)
    prev = stories[j - 1][-1] if j not in (0, 3) else angle - 45
    globe(
        a, angle + (prev - angle) * (1 - ease(p / 1.22)) + p * 4, old, 0.95 + 0.027 * p
    )
    line(a, 98, 99, 870, 99, fg, 3)
    tag(a, slug, 100, 132, fg)
    title(a, year, 252, 92, 208, accent, 3)
    line(a, 98, 460, 98 + 770 * ease(p / 0.65), 460, accent, 8)
    font = "press" if old else False
    words = lines if old else [s.upper() for s in lines]
    h = 98 if old else 134
    k = min(1, 776 / max(glyph(s, h, 0, font).shape[1] for s in words))
    for n, s in enumerate(words):
        e = ease((p - 0.09 * n + 0.03) / 0.39)
        title(a, s, h, 98, 524 + n * 133 + 44 * (1 - e), fg, 0, font, k=k, alpha=e)
    for n in range(74):
        x = 100 + n * 10
        line(
            a,
            x,
            954,
            x,
            954 - (22 if n % 10 == 0 else 9),
            accent if n < p * 18.5 else fg,
            2,
        )
    return a


Y, X = np.mgrid[:H, :W].astype("f")
shade = np.clip(1.18 - ((X - 960) / 1240) ** 2 - ((Y - 480) / 940) ** 2, 0.19, 1)
vign = cv.cvtColor(np.uint8(shade * 255), cv.COLOR_GRAY2BGR)
low = cv.cvtColor(
    np.uint8(np.clip(1.1 - Y / 1030, 0.14, 1) * shade * 255), cv.COLOR_GRAY2BGR
)


# Project the capture as a cloud. At zero rotation every point lands on its source pixel.
ref = crop(base, 642, 358, 1150)
u, v = X[::4, ::4].ravel() - 960, Y[::4, ::4].ravel() - 540
luma = cv.cvtColor(ref, cv.COLOR_BGR2GRAY)[::4, ::4].ravel() / 255.0
z = (luma - 0.6) * 460 + rng.normal(0, 38, len(u))
dots = np.uint8(np.array([76, 163, 255])[None, :] * (1 - 0.7 * luma[:, None]))


def cloud(p):
    a = blank()
    grid(a, p)
    theta = 1.25 * (1 - p) ** 2
    cos, sin = np.cos(theta), np.sin(theta)
    depth = 1900 + z * cos - u * sin
    scale = (1900 + z) / depth
    x = np.int32(960 + (u * cos + z * sin) * scale)
    y = np.int32(540 + v * scale)
    ok = (x >= 0) & (x < W) & (y >= 0) & (y < H)
    a[y[ok], x[ok]] = dots[ok]
    return cv.dilate(a, np.ones((2, 2), np.uint8))


def frame(i):
    t = i / 30
    if t < 4:
        a = canvas.copy()
        globe(a, -35 + 9 * t, True, 1.11 - 0.03 * t)
        a = blend(a, canvas, 0.52 * (1 - ease(t / 3)))
        for j, word in enumerate(["REMEMBER", "THESE", "HEADLINES?"]):
            e = ease((t - 0.38 * j) / 0.62)
            title(
                a,
                word,
                169,
                91,
                289 + j * 157 + 42 * (1 - e),
                red if j == 2 else black,
                1,
                alpha=e,
            )
        line(a, 94, 223, 94 + 735 * ease(t / 0.85), 223, red, 6)
    elif t < 16 or 24 <= t < 36:
        a = news(t)
    elif t < 20:
        p = t - 16
        a = cv.multiply(crop(base, 635, 350, 1140 - 65 * p), low, scale=1 / 255)
        title(a, "SEPTEMBER 2003", 36, 109, 620, white, 6, True)
        title(a, "ZERO HOUR", 218, 102, 690, white, 3)
        title(
            a, "HITS SHELVES.", 102, 106, 889, orange, 2, alpha=ease((p - 0.36) / 0.35)
        )
    elif t < 24:
        p = sat((t - 20) / 3.65)
        a = night.copy()
        grid(a, t)
        title(a, str(2003 + int(23 * p**1.58)), 556, 960, 305, white, 8, center=True)
        for n in range(24):
            x = 330 + n * 55
            line(
                a,
                x,
                835,
                x,
                870 if n % 5 else 902,
                orange if n <= 23 * p**1.58 else white,
                5,
            )
    elif t < 40:
        p = t - 36
        a = night.copy()
        split = int(960 * ease(p / 0.56))
        a[:, :split] = canvas[:, :split]
        for j, (year, fg, accent) in enumerate(
            [("2002", black, red), ("2026", white, orange)]
        ):
            x = 480 + 960 * j
            e = ease((p - 0.23) / 0.45)
            title(a, year, 222, x, 185, accent, 3, center=True, alpha=e)
            for n, phrase in enumerate(stories[1][3]):
                title(
                    a,
                    phrase.upper() if j else phrase,
                    114 if j else 91,
                    x,
                    433 + 114 * n,
                    fg,
                    0,
                    False if j else "press",
                    True,
                    alpha=e,
                )
        e = ease((p - 0.68) / 0.4)
        cv.rectangle(
            a, (int(960 - 428 * e), 826), (int(960 + 428 * e), 955), orange, -1
        )
        title(a, "24 YEARS APART", 88, 960, 854, ink, 3, center=True, alpha=e)
    elif t < 46:
        p = t - 40
        a = night.copy()
        if p < 2.5:
            title(
                a,
                "THE GAME WAS FICTION.",
                142,
                960,
                474,
                white,
                1,
                center=True,
                k=0.96 + 0.028 * p,
            )
        else:
            title(a, "WHY DOES IT STILL", 165, 960, 355, white, 1, center=True)
            title(
                a,
                "FEEL SO REAL?",
                225,
                960,
                530,
                orange,
                1,
                center=True,
                alpha=ease((p - 3.1) / 0.36),
            )
    elif t < 50:
        p = t - 46
        a = cloud(min(1, p / 1.8)) if p < 2.25 else night.copy()
        if p > 1.25:
            x = int(W * sat(p - 1.25))
            b = cv.multiply(
                crop(base, 642, 358, 1150 - 62 * (p - 1.25)), vign, scale=1 / 255
            )
            a[:, :x] = b[:, :x]
            if x < W:
                line(a, x, 0, x, H, orange, 5)
        if p > 1.8:
            cv.rectangle(a, (100, 872), (485, 958), ink, -1)
            tag(a, "LONE EAGLE", 140, 902)
            line(a, 100, 872, 100, 958, orange, 7)
    elif t < 54:
        p = t - 50
        w = 1210 + 120 * p
        a = cv.multiply(crop(menu, 750 + 34 * p, w * 9 / 32 + 6, w), low, scale=1 / 255)
        title(a, "WELCOME BACK,", 133, 120, 587, white, 3)
        title(a, "GENERAL.", 246, 115, 724, orange, 1, alpha=ease((p - 0.35) / 0.4))
    else:
        p = t - 54
        a = crop(menu, 925, 815, 1600 + p * 30)
        a = cv.addWeighted(cv.multiply(a, vign, scale=1 / 255), 0.26, night, 0.82, 0)
        e = ease(p / 0.5)
        k = 1 + 0.14 * (1 - e) + 0.007 * p
        title(a, "COMMAND & CONQUER", 54, 960, 148, white, 14, center=True)
        title(a, "GENERALS", 325, 960, 394 - 136 * k, white, 5, center=True, k=k)
        title(a, "ZERO HOUR", 112, 960, 565, white, 16, center=True)
        for side in [-1, 1]:
            line(a, 960 + side * 345, 610, 960 + side * (345 + 315 * e), 610, orange, 4)
        title(
            a,
            "NOW IN RUST",
            112,
            960,
            734,
            orange,
            8,
            center=True,
            alpha=ease((p - 0.45) / 0.38),
        )
        title(
            a,
            "github.com/bernaferrari/CnC_Generals_Rust",
            34,
            960,
            912,
            white,
            1,
            True,
            True,
            alpha=ease((p - 0.8) / 0.4),
        )
    g = grain[i * 17 % 100 : i * 17 % 100 + H, i * 31 % 100 : i * 31 % 100 + W]
    a = cv.addWeighted(a, 1, cv.cvtColor(g, cv.COLOR_GRAY2BGR), 0.65, -3.25)
    return cv.convertScaleAbs(
        a, alpha=min(sat((t + 0.04) / 0.18), sat((60 - t) / 0.75))
    )


if "proof" in sys.argv:
    frames = [
        cv.resize(frame(i * 30), (480, 270), interpolation=cv.INTER_AREA)
        for i in (2, 6, 10, 14, 18, 22, 26, 30, 34, 38, 41, 44, 47, 49, 52, 57)
    ]
    cv.imwrite(
        "/tmp/cncproof2.jpg",
        np.vstack([np.hstack(frames[i : i + 4]) for i in range(0, 16, 4)]),
    )
else:
    proc = subprocess.Popen(
        "ffmpeg -y -loglevel error -f rawvideo -pix_fmt bgr24 -s 1920x1080 -r 30 -i - -i score.wav -c:v libx264 -preset veryfast -crf 15 -pix_fmt yuv420p -c:a aac -b:a 256k -movflags +faststart Zero-Hour-Rust-60s-master.mp4".split(),
        stdin=subprocess.PIPE,
    )
    for i in range(1800):
        f = frame(i)
        if i == 1710:
            cv.imwrite("Cover.jpg", f, [cv.IMWRITE_JPEG_QUALITY, 96])
        proc.stdin.write(f.tobytes())
    proc.stdin.close()
    sys.exit(proc.wait())
