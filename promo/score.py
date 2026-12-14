import numpy as np
from scipy.signal import butter, sosfilt
from scipy.io.wavfile import write

sr = 48000
mix = np.zeros((sr * 36, 2))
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


# The newsreel runs at 80 BPM. Double the subdivision for the present day.
for j in range(12):
    b = j * 3
    root = [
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
        43.65,
        36.71,
    ][j]
    for k, p in [(1, 0), (2, -0.65), (3, 0.65), (4, 0.25)]:
        note(b, 4.4, root * k, "pad", 0.084, p)
    if j not in [4, 8]:
        note(b, 2.3, root, "hit", 0.43)
    for n in range(8):
        t = b + n * 0.375
        if 11.8 < t < 14 or 22.8 < t < 26.9 or t >= 31:
            continue
        note(t, 0.19, 0, "tick", 0.06 if n % 2 == 0 else 0.023, (-1) ** n * 0.44)
        note(
            t,
            0.65,
            root * [2, 2, 3, 4, 2, 3, 2, 4][n],
            "pulse",
            (0.09 if b < 12 else 0.19) * [1, 0.35, 0.75, 0.5][n % 4],
        )
        if n in (0, 4, 7):
            note(t, 0.6, 49, "kick", 0.44)
        if b >= 12 and n in (2, 6):
            note(t, 0.6, 145, "snare", 0.22)
    if j in [0, 3, 5, 7, 9, 10]:
        for n, f in enumerate([293.66, 440, 329.63, 293.66]):
            for r in range(3):
                note(
                    b + n * 0.75 + r * 0.34,
                    1.6,
                    f,
                    "bell",
                    0.108 * 0.5**r,
                    (-1) ** r * 0.46,
                )
for b in [3, 6, 9, 14, 17, 20, 23, 27, 30]:
    note(b - 0.85, 0.85, 0, "rush", 0.32)
    note(b, 1.7, 36.71, "hit", 0.38)
for n in range(23):
    note(12 + 2 * (n / 23) ** 0.63, 0.085, 945, "tick", 0.12)
for dt in [0.071, 0.117, 0.177]:
    i = round(sr * dt)
    mix[i:] += mix[:-i, ::-1] * 0.105
mix *= np.clip((36 - np.arange(len(mix)) / sr) / 2, 0, 1)[:, None]
write("score.wav", sr, (np.tanh(mix * 1.3) * 28100).astype("int16"))
