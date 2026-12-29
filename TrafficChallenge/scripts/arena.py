"""Create independent local solver repositories without copying build artifacts."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PROJECT = ("Cargo.toml", "Cargo.lock", "src")
EXTRAS = ("tests", "README.md", "AGENTS.md", ".gitignore", "scripts", "PROTOCOL.md",
          "CONTROL.md", "LOGISTICS.md", "PERFORMANCE.md", "isolation")


def source_file(path):
    """Exclude packs, ledgers, logs, modules and generated reports from copied trees."""
    if len(path.parts) == 1:
        return True
    root = path.parts[0]
    if root in ("src", "tests"):
        return (path.suffix == ".rs" or path == Path("src/player.html")
                or (path.parent == Path("src/replay") and path.suffix in (".js", ".css")))
    if root == "scripts":
        return path.suffix == ".py" or path.name == "report.css"
    if root == "isolation":
        return path.name in ("Dockerfile", "Dockerfile.dockerignore", "README.md",
                             "entrypoint.sh", "run.py", "test_run.py")
    if root == "web":
        return (path.suffix in (".tsx", ".ts", ".mjs", ".css", ".svg", ".webp") or
                path.name in ("package.json", "package-lock.json", "tsconfig.json",
                              "components.json", ".prettierrc", "NOTICE.txt"))
    return False


def copy_source(src, dst):
    """Only regular files and directories belong in a submission."""
    if src.is_symlink():
        raise ValueError(f"refusing to copy symbolic link {src}")
    if src.is_file():
        if not source_file(src.relative_to(ROOT)):
            return
        shutil.copy2(src, dst)
    elif src.is_dir():
        dst.mkdir()
        for entry in sorted(src.iterdir()):
            if entry.name not in (".git", "target", "dist", "node_modules", "__pycache__", ".DS_Store"):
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


def make_blind(snapshot):
    """Build a starter-only practice checkout before its first Git commit."""
    def replace(path, content):
        (snapshot / path).write_text(content, encoding="utf-8")

    # Keep module resolution working under rustfmt, but fail explicitly if
    # someone asks for a reference policy that was withheld.
    for name in ("baselines", "hybrid"):
        replace(f"src/{name}.rs", 'compile_error!("Reference solvers are withheld in a blind checkout.");\n')
    shutil.rmtree(snapshot / "src/hybrid")
    replace("src/evaluation/demo.rs", "// Interactive courses are withheld in blind practice.\n")
    replace("src/scenarios/tactics.rs", """use super::*;
pub const NAMES: &[&str] = &[];

pub(super) fn build_tactics(_: &str, _: &mut generated::Layout) -> Option<Scene> {
    None
}
""")
    replace("src/scenarios/field.rs", """use super::*;
pub const NAMES: &[&str] = &[];
#[cfg(test)]
pub(super) const ROSTER: &[(usize, usize)] = &[];

pub(super) fn build_field(_: &str, _: &mut generated::Layout) -> Option<Scene> {
    None
}
""")
    shutil.rmtree(snapshot / "src/scenarios/battlefield", ignore_errors=True)
    for module, names in (("battlefield", ("NAMES", "DYNAMICS")), ("logistics", ("LOGISTICS", "GROUPS")),
                          ("workloads", ("SCALE", "ENDURANCE")), ("armor", ("NAMES",))):
        constants = "".join(f"pub const {n}: &[&str] = &[];\n" for n in names)
        replace(f"src/scenarios/{module}.rs", "use super::*;\n" + constants + """
pub(super) fn build(_: &str, _: &mut generated::Layout) -> Option<Scene> {
    None
}
""")
    for test in ("logistics.rs", "trace.rs"):
        (snapshot / "tests" / test).unlink(missing_ok=True)
    for path in ("scripts/publish.py", "scripts/test_publish.py", "scripts/release_validation.py",
                 "scripts/test_trials.py"):
        (snapshot / path).unlink(missing_ok=True)
    # Never include the organizer's course manifest in the baseline commit.
    bench = (snapshot / "scripts/bench.py").read_text(encoding="utf-8").splitlines(keepends=True)
    replace("scripts/bench.py", "".join("STANDARD = PRACTICE\n" if line.startswith("STANDARD = ")
                                       else line for line in bench))
    logistics = (snapshot / "LOGISTICS.md").read_text(encoding="utf-8")
    replace("LOGISTICS.md", logistics.replace("[tests](tests/logistics.rs)", "organizer tests"))
    replace("README.md", """# Traffic Challenge practice checkout

Edit only src/solver.rs and its submodules. The organizer evaluates additional
course families with the same observation and command interface. The local
standard suite covers 23 practice courses. Scores are local diagnostics.
The organizer uses a separate clean judge. Read AGENTS.md and PROTOCOL.md.

```sh
rustup target add wasm32-unknown-unknown
cargo test --release --features judge --locked
python3 scripts/bench.py build runs/starter.wasm
python3 scripts/bench.py judge runs/starter.wasm --suite quick --out runs/baseline.json
cargo run --release --locked -- gate --replay runs/gate.replay.html
```

After editing, replace `your-name` with the unique module name for this attempt.
Compare both modules on the same practice layouts. The last command runs all
23 courses with two seeds and two actor orders.

```sh
python3 scripts/bench.py build runs/your-name.wasm
python3 scripts/bench.py judge runs/starter.wasm runs/your-name.wasm --out runs/practice.json
```

Use the default solver features. Submit only your named Wasm module.
The organizer withholds the alternative planners and release packaging.
The additional workload descriptions in the protocol explain the interface.
Commands for withheld courses run only in the organizer checkout.
""")


def split(paths, *, blind=False):
    if len({p.resolve() for p in paths}) != len(paths):
        raise ValueError("use distinct checkout paths")
    # Preflight the entire request before creating the first checkout.
    for path in paths:
        if path.exists() or path.is_symlink():
            raise ValueError(f"choose a new path, {path} already exists")
        if any(other.resolve() in path.resolve().parents for other in paths):
            raise ValueError("checkout paths must not contain one another")
        if any((ROOT / name) in path.resolve().parents for name in PROJECT + EXTRAS + ("web",)):
            raise ValueError("choose a folder outside the copied sources")
    with tempfile.TemporaryDirectory() as tmp:
        snapshot = Path(tmp)
        for name in PROJECT + EXTRAS:
            # Git checkouts omit empty directories.
            if name == "tests" and not (ROOT / name).exists():
                continue
            copy_source(ROOT / name, snapshot / name)
        if blind:
            make_blind(snapshot)
        else:
            for extra in ("PILOT.md", "BATTLEFIELD.md", "TRACES.md", "web"):
                if (ROOT / extra).exists():
                    copy_source(ROOT / extra, snapshot / extra)
        for path in paths:
            shutil.copytree(snapshot, path)
            baseline(path)
            print(f"Created {path}")
