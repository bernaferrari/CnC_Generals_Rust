"""Create independent local solver repositories without copying build artifacts."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PROJECT = ("Cargo.toml", "Cargo.lock", "src")
EXTRAS = ("tests", "README.md", "AGENTS.md", ".gitignore", "scripts", "PROTOCOL.md", "isolation")


def copy_source(src, dst):
    """Only regular files and directories belong in a submission."""
    if src.is_symlink():
        raise ValueError(f"refusing to copy symbolic link {src}")
    if src.is_file():
        shutil.copy2(src, dst)
    elif src.is_dir():
        dst.mkdir()
        for entry in sorted(src.iterdir()):
            if entry.name not in (".git", "target", "__pycache__", ".DS_Store"):
                copy_source(entry, dst / entry.name)
    else:
        raise ValueError(f"missing or unsupported source {src}")


def baseline(directory):
    # A git invocation from a hook may inherit the parent repository's index.
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    git = ["git", "-c", "user.name=Traffic Challenge", "-c", "user.email=arena@example.invalid",
           "-c", "commit.gpgSign=false", "-c", f"core.hooksPath={os.devnull}"]
    try:
        for args in (["init", "--quiet", "--template=", "-b", "main"], ["add", "-f", "."],
                     ["commit", "--quiet", "-m", "Traffic challenge baseline"]):
            subprocess.run(git + args, cwd=directory, env=env, check=True)
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"Warning: no Git baseline in {directory}: {error}", file=sys.stderr)


def split(paths):
    if len({p.resolve() for p in paths}) != len(paths):
        raise ValueError("use distinct checkout paths")
    # Preflight the entire request before creating the first checkout.
    for path in paths:
        if path.exists() or path.is_symlink():
            raise ValueError(f"choose a new path, {path} already exists")
        if any(other.resolve() in path.resolve().parents for other in paths):
            raise ValueError("checkout paths must not contain one another")
        if any((ROOT / name) in path.resolve().parents for name in PROJECT + EXTRAS):
            raise ValueError("choose a folder outside the copied sources")
    with tempfile.TemporaryDirectory() as tmp:
        snapshot = Path(tmp)
        for name in PROJECT + EXTRAS:
            # Git checkouts omit empty directories.
            if name == "tests" and not (ROOT / name).exists():
                continue
            copy_source(ROOT / name, snapshot / name)
        for path in paths:
            shutil.copytree(snapshot, path)
            baseline(path)
            print(f"Created {path}")
