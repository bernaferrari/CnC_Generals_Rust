"""Measure the native shell with an isolated profile and no capture during timing.

Run from GeneralsRust after building the gpui-menu generals binary. The
window is 1920x1080 logical pixels. Check render_size in the report for
the actual resolution. Presentation samples come from the status file,
so FPS uses the monotonic presented-frame counter instead of sample count.
"""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def read_status(path):
    if not path.exists():
        return {}
    fields = dict(line.split("=", 1) for line in path.read_text().splitlines() if "=" in line)
    required = ("logic_frame", "windowed_presented_frames", "present_ms", "render_size")
    return fields if all(fields.get(k) for k in required) else {}


def sample(process, directory, seconds, warmup):
    deadline = time.monotonic() + 90
    first = None
    last = None
    elapsed = 0.
    timings = []
    while process.poll() is None:
        status = read_status(directory / "status.txt")
        now = time.monotonic()
        if now > deadline:
            raise TimeoutError("No advancing menu presentation. Check the host and content paths.")
        if status and status.get("state") in ("Menu", "Shell", "MainMenu"):
            tick = int(status["logic_frame"])
            if first is None and tick >= warmup:
                first = status
                start = now
                deadline = start + seconds + 5
            if first and (not last or status["windowed_presented_frames"] != last["windowed_presented_frames"]):
                if status["render_size"] != first["render_size"] or (last and tick < int(last["logic_frame"])):
                    raise RuntimeError("Resolution or simulation clock changed during sampling")
                timings.append(float(status["present_ms"]))
                last = status
                elapsed = now - start
                if elapsed >= seconds:
                    break
        time.sleep(0.008)
    else:
        raise RuntimeError(f"Game exited during measurement ({process.returncode})")

    def rate(key):
        return (int(last[key]) - int(first[key])) / elapsed

    if len(timings) < 2 or rate("logic_frame") <= 0:
        raise RuntimeError("Insufficient samples or stalled simulation")
    return {
        "render_size": first["render_size"],
        "seconds": elapsed,
        "ticks": [int(s["logic_frame"]) for s in (first, last)],
        "fps": rate("windowed_presented_frames"),
        "logic_hz": rate("logic_frame"),
        "status_samples": len(timings),
        "sampled_present_ms_median": statistics.median(timings),
        "sampled_present_ms_p95": statistics.quantiles(timings, n=20, method="inclusive")[-1],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/generals"))
    parser.add_argument("--limit", type=int, choices=[60, 120, 144], default=60)
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--warmup", type=int, default=300, help="first eligible game tick")
    parser.add_argument("--surface", type=int, choices=[0, 1, 2], default=2)
    parser.add_argument("--particles", type=int, choices=[0, 1, 2], default=2)
    args = parser.parse_args()
    if args.seconds < 1 or args.warmup < 0:
        parser.error("duration must be positive and warmup nonnegative")
    with tempfile.TemporaryDirectory(prefix="world-sample-") as temp:
        directory = Path(temp)
        user = directory / "user"
        user.mkdir()
        (user / "Options.ini").write_text(f"SurfaceDetail = {args.surface}\nParticleEffects = {args.particles}\n")
        (user / "RenderLimit.txt").write_text(str(args.limit))
        control = directory / "control.txt"
        control.touch()
        command = [
            str(args.binary.resolve()), "--ui", "gpui", "-runtime_host=windowed",
            "-runtime_host_private_profile=1", f"-userdata={user}", "-windowed",
            "-width=1920", "-height=1080", f"-gpui_control={control}",
            f"-gpui_status={directory / 'status.txt'}", f"-gpui_frame={directory / 'frame.png'}",
            "-gpui_capture_interval_ms=0",
            "-nologo", "-nointro",
        ]
        with subprocess.Popen(command, stdout=subprocess.DEVNULL,
                              env=dict(os.environ, GENERALS_RUNTIME_HOST_WND="0", RUST_LOG="error")) as process:
            try:
                report = sample(process, directory, args.seconds, args.warmup)
                print(json.dumps(dict(report, requested_limit=args.limit, surface=args.surface, particles=args.particles), indent=2))
            finally:
                with control.open("a") as stream:
                    stream.write("exit\n")
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()


if __name__ == "__main__":
    main()
