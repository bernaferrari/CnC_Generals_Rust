"""Compare a local MIT navigation checkout with the port's static ground zones.

Run from GeneralsRust with an explicit path to a trusted RTS Foundry checkout.
Neither project's dependency graph or lockfile is modified. No game content
or source is written into Foundry.
"""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("foundry", type=Path, help="RTS Foundry repository root")
    args = parser.parse_args()
    workspace = Path(__file__).resolve().parents[3]
    nav = args.foundry.resolve() / "crates/nav"
    if not (nav / "Cargo.toml").is_file():
        parser.error(f"missing navigation package in {nav}")
    sim = workspace / "Code/GameEngine/Sim"
    with tempfile.TemporaryDirectory(prefix="navigation-comparison-") as tmp:
        root = Path(tmp)
        (root / "src").mkdir()
        shutil.copyfile(Path(__file__).with_suffix(".rs"), root / "src/main.rs")
        shutil.copyfile(workspace / "Cargo.lock", root / "Cargo.lock")
        (root / "Cargo.toml").write_text(
            '[workspace]\n[package]\nname = "navigation-comparison"\n'
            'version = "0.0.0"\nedition = "2024"\npublish = false\n'
            '[dependencies]\n'
            f'generals-sim.path = {json.dumps(str(sim), ensure_ascii=False)}\n'
            f'rts-foundry-nav.path = {json.dumps(str(nav), ensure_ascii=False)}\n',
            encoding="utf-8",
        )
        subprocess.run(
            ["cargo", "run", "--offline", "--profile", "test",
             "--manifest-path", str(root / "Cargo.toml")],
            cwd=workspace, check=True,
        )


if __name__ == "__main__":
    main()
