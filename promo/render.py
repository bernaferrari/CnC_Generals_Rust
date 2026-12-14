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


# Camera and labels use inverse and forward orthographic projections respectively.
terrain = cv.imread("inputs/relief.webp", 0)
assert terrain.shape == (3600, 7200)
paper = (184, 208, 223)
black = (26, 29, 30)
red = (29, 47, 180)
canvas = np.full((H, W, 3), paper, np.uint8)
night = blank()
grain = rng.integers(0, 11, (H + 100, W + 100), dtype=np.uint8)
cx, cy = 1400, 524
y_grid, x_grid = np.mgrid[:720, :840].astype("f")
y_grid = y_grid * 1.5 - cy
x_grid = x_grid * 1.5 + 660 - cx
edge = np.clip((x_grid + cx - 808) / 310, 0, 1)
edge *= edge * (3 - 2 * edge)


def smooth(x):
    u = sat(x)
    return u * u * (3 - 2 * u)


def palette(bg, fg):
    return np.uint8(
        np.array(bg) + (np.array(fg) - bg) * np.arange(256)[:, None] / 255
    ).reshape(256, 1, 3)


palettes = [palette(ink, [236, 202, 151]), palette(paper, [18, 20, 23])]


def atlas(a, cam, old):
    yaw, pitch, radius = map(float, cam)
    s, c = map(float, (np.sin(np.radians(pitch)), np.cos(np.radians(pitch))))
    x, y = x_grid / radius, y_grid / radius
    z = cv.sqrt(np.maximum(0, 1 - x * x - y * y))
    east = z * c + y * s
    north = z * s - y * c
    longitude = cv.phase(east, x, angleInDegrees=True)
    latitude = cv.phase(cv.magnitude(east, x), north, angleInDegrees=True)
    latitude[latitude > 180] -= 360
    dx = (longitude + yaw + 180) * 20
    dy = (90 - latitude) * 20
    shade = cv.remap(terrain, dx, dy, cv.INTER_LINEAR, borderMode=cv.BORDER_WRAP)
    light = np.clip(0.52 + 0.48 * z - 0.28 * y - 0.17 * x, 0.24, 1.1)
    field = shade * light
    # Graduated meridians and parallels keep their spacing as the camera dives.
    for axis in (dx, dy):
        dist = cv.absdiff(axis, np.rint(axis / 300) * 300)
        field += np.maximum(0, 1 - dist * (radius / 1500)) * 26
    field[z == 0] = 0
    sphere = cv.LUT(
        cv.cvtColor(np.uint8(np.minimum(field * edge, 255)), cv.COLOR_GRAY2BGR),
        palettes[int(old)],
    )
    a[:, 660:] = cv.resize(sphere, (1260, H))
    if radius < 920:
        for d in [1, 12]:
            cv.ellipse(
                a,
                (cx, cy),
                (int(radius + d), int(radius + d)),
                0,
                -120,
                120,
                (108, 126, 141) if old else (109, 96, 76),
                1,
                cv.LINE_AA,
            )


def project(cam, longitude, latitude):
    yaw, pitch, radius = map(float, cam)
    dl, lat, phi = np.radians([longitude - yaw, latitude, pitch])
    x = np.cos(lat) * np.sin(dl)
    y = np.cos(phi) * np.sin(lat) - np.sin(phi) * np.cos(lat) * np.cos(dl)
    return (round(cx + x * radius), round(cy - y * radius))


# Place names refer to entire regions. Capitals represent diplomatic parties.
sites = [
    [("ISRAEL", 35, 31.6)],
    [("BEIJING", 116.4, 39.9), ("WASHINGTON", -77.04, 38.9)],
    [("IRAQ", 43.7, 33)],
    [("IRAN", 53.7, 32.4)],
    [("GAZA", 34.4, 31.45)],
    [("BEIJING", 116.4, 39.9), ("WASHINGTON", -77.04, 38.9)],
]
views = np.array(
    [
        (34, 31, 2130),
        (199, 76, 528),
        (44, 32, 1980),
        (54, 32, 1590),
        (34, 31, 2520),
        (199, 76, 528),
    ]
)


def camera(t, first, last):
    # Pull out ahead of a cut, turn through it and settle on the next beat.
    cam = (
        np.array([-32 + 8 * t, 20, 550 + 15 * t])
        if first == 0
        else np.array([-7, 32, 590])
    )
    for j in range(first, last):
        p = t - stories[j][0]
        if p < -0.74:
            break
        goal = views[j].copy()
        goal[0] += 360 * round((cam[0] - goal[0]) / 360)
        goal[0] += 1.4 * (sat(p / 4) - 0.5)
        goal[2] *= 1 + 0.065 * sat(p / 4)
        mix = smooth((p + 0.74) / 1.52)
        near = 1340 if j == 4 else 495
        departure = cam[2]
        cam = cam * (1 - mix) + goal * mix
        cam[2] = (
            near
            + (departure - near) * (1 - smooth((p + 0.74) / 0.78))
            + (goal[2] - near) * smooth((p - 0.04) / 0.74)
        )
    return cam


def locator(a, j, cam, p, old):
    accent = red if old else orange
    spots = sites[j]
    e = ease((p - 0.59) / 0.37) * (1 - smooth((p - 3.15) / 0.18))
    if e <= 0:
        return
    layer = a.copy()
    coords = [project(cam, x, y) for _, x, y in spots]
    if len(coords) == 2:
        left, right = coords
        path = []
        for u in np.linspace(0, ease((p - 0.6) / 1.4), 96):
            path.append(
                (
                    int(left[0] * (1 - u) + right[0] * u),
                    int(left[1] * (1 - u) + right[1] * u - 170 * 4 * u * (1 - u)),
                )
            )
        cv.polylines(layer, [np.int32(path)], False, accent, 6, cv.LINE_AA)
    for m, ((name, _, _), pt) in enumerate(zip(spots, coords)):
        x, y = pt
        for n in range(2):
            q = ((p - 0.52) * 0.72 + n * 0.5) % 1
            r = round(22 + q * 105)
            tone = tuple(int(v) for v in np.array(accent) * (1 - q) + layer[y, x] * q)
            cv.circle(layer, pt, r, tone, 4 if q < 0.5 else 2, cv.LINE_AA)
        cv.circle(layer, pt, 19, ink, -1, cv.LINE_AA)
        cv.circle(layer, pt, 14, white, -1, cv.LINE_AA)
        cv.circle(layer, pt, 10, accent, -1, cv.LINE_AA)
        sign = -1 if m else 1
        vertical = 1 if len(coords) > 1 else -1
        width = glyph(name, 34, 3, True).shape[1] + 46
        bx = x + sign * 88
        by = y + vertical * (126 + 28 * (1 - e))
        line(layer, x + sign * 13, y + vertical * 16, bx, by, ink, 7)
        line(layer, x + sign * 13, y + vertical * 16, bx, by, accent, 4)
        bx = int(bx - width if m else bx)
        by = int(by)
        cv.rectangle(layer, (bx, by - 37), (bx + width, by + 37), ink, -1)
        line(layer, bx, by - 37, bx + width, by - 37, orange, 5)
        title(layer, name, 34, bx + 23, by - 13, white, 3, True)
    cv.addWeighted(layer, e, a, 1 - e, 0, dst=a)


stories = [
    (
        4,
        "2002",
        "JANUARY  /  MIDDLE EAST",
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
    (12, "2003", "MARCH  /  MIDDLE EAST", ["U.S.-led forces", "invade Iraq"], 44),
    (24, "2026", "FEBRUARY  /  MIDDLE EAST", ["U.S. and Israel", "strike Iran"], 54),
    (
        28,
        "2026",
        "GAZA  /  MIDDLE EAST",
        ["Israel–Hamas", "ceasefire under", "strain"],
        35,
    ),
    (32, "2026", "DIPLOMACY", ["U.S. and China", "meet amid", "tensions"], 110),
]


def news(t):
    j = max(i for i, row in enumerate(stories) if t >= row[0])
    start, year, slug, lines, _ = stories[j]
    p = t - start
    old = j < 3
    a = canvas.copy() if old else night.copy()
    cam = camera(t, 0, 3) if old else camera(t, 3, 6)
    atlas(a, cam, old)
    locator(a, j, cam, p, old)
    fg, accent = (black, red) if old else (white, orange)
    leave = smooth((p - 3.42) / 0.58)
    arrive = ease(p / 0.47)
    line(a, 98, 99, 870, 99, fg, 3)
    # Keep the year anchored between stories that share a date.
    title(
        a,
        slug,
        27,
        100,
        132 + 30 * (1 - arrive - leave),
        fg,
        4,
        True,
        alpha=arrive * (1 - leave),
    )
    year_opacity = (arrive if j in (0, 2, 3) else 1) * (
        1 - leave if j in (1, 2, 5) else 1
    )
    title(a, year, 252, 92, 208, accent, 3, alpha=year_opacity)
    line(a, 98, 460, 870, 460, fg, 2)
    line(a, 98, 460, 98 + 772 * sat(p / 4), 460, accent, 9)
    font = "press" if old else False
    words = lines if old else [s.upper() for s in lines]
    h = 98 if old else 134
    k = min(1, 776 / max(glyph(s, h, 0, font).shape[1] for s in words))
    for n, s in enumerate(words):
        e = ease((p - 0.065 * n) / 0.5)
        out = smooth((p - 3.42 - 0.055 * n) / 0.45)
        title(
            a,
            s,
            h,
            98,
            524 + n * 133 + 84 * (1 - e) - 75 * out,
            fg,
            0,
            font,
            k=k,
            alpha=e * (1 - out),
        )
    for n in range(3):
        line(a, 100 + n * 83, 948, 165 + n * 83, 948, accent if n == j % 3 else fg, 7)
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


def scene(i):
    t = i / 30
    if t < 4:
        a = canvas.copy()
        atlas(a, camera(t, 0, 3), True)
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
                alpha=e * (1 - smooth((t - 3.35) / 0.5)),
            )
        line(
            a,
            94,
            223,
            94 + 735 * ease(t / 0.85) * (1 - smooth((t - 3.4) / 0.6)),
            223,
            red,
            6,
        )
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
            for n, phrase in enumerate(
                ["Middle East", "instability", "U.S.–China tensions"]
            ):
                title(
                    a,
                    phrase.upper() if j else phrase,
                    75 if n == 2 else (114 if j else 91),
                    x,
                    411 + 114 * n + (53 if n == 2 else 0),
                    fg,
                    0,
                    False if j else "press",
                    True,
                    alpha=ease((p - 0.3 - 0.23 * n) / 0.42),
                )
        e = ease((p - 1.25) / 0.4)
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
                crop(
                    base,
                    642,
                    358 + 28 * smooth((p - 1.25) / 2.75),
                    1150 - 167 * smooth((p - 1.25) / 2.75),
                ),
                vign,
                scale=1 / 255,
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
        k = 1 + 0.30 * (1 - e) + 0.007 * p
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
            alpha=ease((p - 0.9) / 0.38),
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
            alpha=ease((p - 1.38) / 0.4),
        )
    return a


def frame(i):
    t = i / 30
    a = scene(i)
    # Carry the outgoing shot across the edit in a feathered, angled wipe.
    for cut in (16, 20, 24, 36, 50):
        if cut - 0.25 < t < cut + 0.25:
            progress = smooth((t - cut + 0.25) / 0.5)
            prev = a if t < cut else scene(cut * 30 - 1)
            nxt = a if t >= cut else scene(cut * 30)
            ramp = np.clip((progress * 2260 - X - 0.22 * Y) / 96, 0, 1)
            weight = cv.cvtColor(np.uint8(255 * ramp), cv.COLOR_GRAY2BGR)
            a = cv.add(
                cv.multiply(prev, cv.bitwise_not(weight), scale=1 / 255),
                cv.multiply(nxt, weight, scale=1 / 255),
            )
            break
    if 45.46 < t < 46:
        a = blend(a, night, smooth((t - 45.46) / 0.54))
    if 46 <= t < 46.4:
        a = blend(night, a, ease((t - 46) / 0.4))
    if 53.55 < t < 54:
        a = blend(a, night, smooth((t - 53.55) / 0.45))
    if 54 <= t < 54.35:
        a = blend(night, a, ease((t - 54) / 0.35))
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
