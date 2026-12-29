"""Judge compiled Wasm in a resource-limited local Docker container on a Unix host."""
import argparse
import json
import os
from pathlib import Path
import re
import secrets
import selectors
import stat
import subprocess
import sys
import tempfile
import time

MIB = 1024 * 1024
IMAGE = "traffic-judge:0.5"


def stage(source, destination, limit):
    # Check the open descriptor. A symlink or FIFO cannot redirect or stall intake.
    fd = os.open(source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise ValueError(f"not a regular file: {source}")
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"input exceeds {limit} bytes: {source}")
    with destination.open("xb") as snapshot:
        snapshot.write(data)
    destination.chmod(0o444)


def prepare(args, inputs):
    if not 1 <= len(args.modules) <= 32 or len({p.name for p in args.modules}) != len(args.modules):
        raise ValueError("use 1–32 modules with distinct filenames")
    if args.reference and args.reference not in {p.name for p in args.modules}:
        raise ValueError("--reference must name a submitted module")
    if not re.fullmatch(r"[a-z][a-z0-9-]*", args.scene):
        raise ValueError("expected a course or suite name")
    if args.image != IMAGE and not re.fullmatch(r"sha256:[0-9a-f]{64}", args.image):
        raise ValueError("use a local image ID from docker image inspect")
    if "," in str(inputs):
        raise ValueError("choose a TMPDIR without commas for Docker bind mounts")

    inputs.mkdir()
    inputs.chmod(0o755)  # nested in a private 0700 temporary directory
    command = []
    for path in args.modules:
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*\.wasm", path.name):
            raise ValueError("use simple alphanumeric module names ending in .wasm")
        stage(path, inputs / path.name, 4 * MIB)
        command.append(f"/input/{path.name}")
    if args.pack:
        stage(args.pack, inputs / "pack.json", MIB)
        command.extend(["--pack", "/input/pack.json"])
    if args.reference:
        command.extend(["--reference", args.reference])
    if args.timeout:
        command.extend(["--timeout", str(args.timeout)])
    return command + ["--scene", args.scene, "--repeat", str(args.repeat)]


def container(name, inputs, image, command):
    return [
        "docker", "run", "--name", name, "--rm", "--pull=never", "--network=none",
        "--read-only", "--user=65532:65532", "--cap-drop=ALL",
        "--security-opt=no-new-privileges", "--pids-limit=64", "--cpus=1",
        "--memory=2g", "--memory-swap=2g", "--ulimit=nofile=256:256",
        "--ulimit=core=0:0", "--log-driver=none",
        "--tmpfs", "/tmp:rw,nosuid,nodev,noexec,size=256m,mode=1777",
        "--mount", f"type=bind,src={inputs},dst=/input,readonly",
        image, *command,
    ]


def collect(process, deadline):
    # Do not let a noisy process exhaust host memory, disk or the round deadline.
    data = bytearray()
    diagnostics = 0
    with selectors.DefaultSelector() as streams:
        streams.register(process.stdout, selectors.EVENT_READ)
        streams.register(process.stderr, selectors.EVENT_READ)
        while streams.get_map():
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not (ready := streams.select(remaining)):
                raise TimeoutError("round timed out")
            for key, _ in ready:
                chunk = os.read(key.fd, 65536)
                if not chunk:
                    streams.unregister(key.fd)
                elif key.fileobj is process.stdout:
                    data.extend(chunk)
                    if len(data) > 64 * MIB:
                        raise ValueError("report exceeds 64 MiB")
                else:
                    diagnostics += len(chunk)
                    if diagnostics > 4 * MIB:
                        raise ValueError("diagnostics exceed 4 MiB")
                    # Escape terminal control sequences in diagnostics from the guest.
                    sys.stderr.write(re.sub(r"[^ -~\n]", "?", chunk.decode("ascii", "replace")))
                    sys.stderr.flush()
    status = process.wait(timeout=max(0, deadline - time.monotonic()))
    if status not in (0, 1) or not data:
        raise ValueError(f"no complete report (Docker exit {status})")
    return status, data


def run(command, name, seconds):
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          stdin=subprocess.DEVNULL) as process:
        try:
            return collect(process, time.monotonic() + seconds)
        except BaseException:
            # Killing just the attached client can leave its container running.
            process.kill()
            subprocess.run(["docker", "rm", "-f", name], stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, timeout=15, check=False)
            raise


def positive(value):
    if int(value) < 1:
        raise argparse.ArgumentTypeError("expected a positive integer")
    return int(value)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("modules", type=Path, nargs="+")
    parser.add_argument("--out", type=Path, required=True, help="new JSON report")
    parser.add_argument("--image", default=IMAGE, help="trusted local image ID")
    parser.add_argument("--pack", type=Path)
    parser.add_argument("--scene", "--suite", default="all")
    parser.add_argument("--repeat", type=positive, default=1)
    parser.add_argument("--reference", help="module filename, including .wasm")
    parser.add_argument("--timeout", type=positive, help="seconds per trial")
    parser.add_argument("--round-timeout", type=positive, default=3600, help="seconds for all trials")
    args = parser.parse_args(argv)
    if args.out.suffix != ".json" or args.out.exists() or args.out.is_symlink():
        parser.error("choose a new .json report path")
    with tempfile.TemporaryDirectory() as temp:
        inputs = Path(temp).resolve() / "input"
        command = prepare(args, inputs)
        name = "traffic-" + secrets.token_hex(12)
        status, data = run(container(name, inputs, args.image, command), name, args.round_timeout)
    payload = json.loads(data)
    if not isinstance(payload, dict) or not isinstance(payload.get("contestants"), list):
        raise ValueError("malformed judge report")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with open(args.out, "xb", opener=lambda path, flags: os.open(path, flags, 0o600)) as report:
        report.write(data)
    print(f"Saved {args.out}", file=sys.stderr)
    return status


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"isolation: {error}")
