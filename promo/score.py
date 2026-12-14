import numpy as np
from scipy.signal import butter, sosfilt
from scipy.io.wavfile import write

sr = 48000
mix = np.zeros((sr * 60, 2))
rng = np.random.default_rng(37)
pi = np.pi


def note(start, length, hz, kind, vol, pan=0):
    t = np.arange(round(sr * length)) / sr
    noise = rng.normal(size=len(t))

    def filt(f):
        return sosfilt(butter(2, f, fs=sr, output="sos"), noise)

    phase = t * hz * 2 * pi
    if kind == "kick":
        s = np.sin(phase + 34 * (1 - np.exp(-38 * t))) * np.exp(
            -7 * t
        ) + 0.25 * noise * np.exp(-170 * t)
    if kind == "snare":
        s = (filt(5900) - filt(1050) + 0.55 * np.sin(phase)) * np.exp(-13 * t)
    if kind == "tick":
        s = (noise - filt(9000)) * np.exp(-65 * t)
    if kind == "pad":
        s = (
            sum(
                np.sin(phase * k + t * d) * k**-1.3
                for k in range(1, 8)
                for d in [-2.6, 2.6]
            )
            * 0.5
            * np.sin(pi * t / length) ** 0.65
        )
    if kind == "pulse":
        s = np.tanh(
            1.6 * np.sin(phase) + 0.45 * np.sin(phase * 2) + 0.35 * np.sin(phase * 3.01)
        ) * np.exp(-5 * t)
    if kind == "bell":
        s = sum(
            np.sin(phase * k) * a
            for k, a in [(1, 1), (2.002, 0.45), (3.98, 0.17), (6.7, 0.08)]
        ) * np.exp(-3.8 * t)
    if kind == "rush":
        s = (filt(1600) - filt(180)) * np.exp(-3.7 * (length - t))
    if kind == "hit":
        s = (filt(900) * 2 + np.sin(phase + 27 * (1 - np.exp(-6 * t)))) * np.exp(
            -1.85 * t
        )
    s *= np.minimum(1, t * 500) * np.clip((length - t) * 30, 0, 1) * vol
    i = round(start * sr)
    n = min(len(s), len(mix) - i)
    mix[i : i + n] += s[:n, None] * np.sqrt([1 - pan, 1 + pan])


# Eight beats per scene at 120 BPM, dropping to half time for the archive.
roots = [
    36.71,
    36.71,
    32.7,
    30.87,
    36.71,
    36.71,
    30.87,
    32.7,
    36.71,
    30.87,
    36.71,
    36.71,
    43.65,
    32.7,
    36.71,
]
for j, root in enumerate(roots):
    b = j * 4
    for k, pan in [(1, 0), (2, -0.65), (3, 0.65), (4, 0.25)]:
        note(b, 5.6, root * k, "pad", 0.06 if b < 20 else 0.087, pan)
    if b in (0, 16, 24, 36, 40, 48, 56):
        note(b, 2.4, root, "hit", 0.36)
    for n in range(16):
        t = b + n * 0.25
        if t < 4 or 20 <= t < 24 or 36 <= t < 46 or t >= 54:
            continue
        if t < 20 and n % 2:
            continue
        note(t, 0.19, 0, "tick", 0.056 if n % 2 == 0 else 0.021, (-1) ** n * 0.45)
        note(
            t,
            0.62,
            root * [2, 2, 3, 4, 2, 3, 2, 4][n % 8],
            "pulse",
            (0.12 if b < 20 else 0.19) * [1, 0.38, 0.72, 0.52][n % 4],
        )
        if n % 8 in (0, 3, 6):
            note(t, 0.55, 49, "kick", 0.45)
        if t >= 24 and n % 8 in (2, 6):
            note(t, 0.6, 145, "snare", 0.21)
    if j in [0, 4, 6, 11, 12, 13]:
        for n, f in enumerate([293.66, 440, 329.63, 293.66]):
            for r in range(3):
                note(b + n + 0.34 * r, 1.8, f, "bell", 0.104 * 0.5**r, (-1) ** r * 0.46)
for b in [4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 43.1, 46, 50, 54]:
    note(b - 0.86, 0.86, 0, "rush", 0.29)
    note(b, 1.7, 36.71, "hit", 0.41)
for n in range(23):
    note(20 + 3.65 * ((n + 1) / 23) ** (1 / 1.58), 0.1, 945, "tick", 0.13)
for n, f in enumerate([293.66, 440, 587.33]):
    note(54.9 + n * 0.33, 3, f, "bell", 0.17)
# Stereo sweeps follow each camera move. Two notes mark the arrival.
for cut in [4, 8, 12, 24, 28, 32]:
    note(cut - 0.7, 0.85, 0, "rush", 0.42, -0.75)
    note(cut - 0.42, 0.85, 0, "rush", 0.38, 0.75)
    note(cut + 0.65, 0.34, 880, "bell", 0.066, -0.24)
    note(cut + 0.76, 0.26, 1320, "bell", 0.045, 0.24)
# Tightening percussion leads into a held breath, then the game theme returns.
for n in range(48):
    t = 32 + n * 0.125
    note(
        t,
        0.17,
        146,
        "snare",
        (0.018 + 0.09 * (n / 48) ** 2) * (1 if n % 2 == 0 else 0.54),
        0.25 * (-1) ** n,
    )
for n in range(24):
    t = 38 + 1.88 * (n / 24) ** 0.78
    note(t, 0.15, 184, "snare", 0.065 + 0.12 * (n / 24), 0.2 * (-1) ** n)
for b in (36, 38, 40, 41.5, 42.5, 43.25, 43.75, 44.25):
    note(b, 0.57, 52, "kick", 0.46)
for b in (46, 47.25, 48, 50, 54, 54.9):
    note(b, 1.7, 36.71, "hit", 0.48)
    for k in (2, 3, 4, 6):
        note(b, 1.6, 36.71 * k, "pad", 0.084)
for dt in [0.071, 0.117, 0.177]:
    i = round(sr * dt)
    mix[i:] += mix[:-i, ::-1] * 0.105
for start, stop in [(44.68, 46), (53.48, 54)]:
    section = mix[round(sr * start) : round(sr * stop)]
    section *= np.clip(1 - np.arange(len(section)) / (0.31 * sr), 0.018, 1)[:, None]
mix *= np.clip((60 - np.arange(len(mix)) / sr) / 2, 0, 1)[:, None]
write("score.wav", sr, (np.tanh(mix * 1.3) * 28100).astype("int16"))
