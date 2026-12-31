"""Enforce normal Cargo dependencies of the headless simulation and shared contracts."""

import json
from pathlib import Path
import subprocess
import sys


WORKSPACE = Path(__file__).resolve().parents[3]
DOMAIN = "generals_game_domain"
SIM = "generals-sim"
ALLOWED_WORKSPACE = {
    DOMAIN: set(),
    "generals_presentation": {DOMAIN},
    SIM: {
        DOMAIN, "generals_map", "ww3d-collision", "game_engine",
        # Common's current CPU-side support libraries.
        "eac_compression", "generals_compression", "lzh_compression",
        "generals_fx", "ww3d-animation", "ww3d-core",
    },
}
GRAPHICS = {"wgpu", "wgpu-core", "wgpu-hal", "winit", "gpui", "gpui-kit"}
AUDIO = {"rodio", "cpal"}


def dependency_errors(workspace: Path) -> list[str]:
    def cargo(*args: str) -> str:
        return subprocess.check_output(
            ["cargo", *args, "--locked", "--color", "never"], cwd=workspace, text=True
        )

    metadata = json.loads(cargo("metadata", "--format-version", "1", "--no-deps"))
    packages = {package["name"] for package in metadata["packages"]}

    def dependencies(root: str, *args: str) -> set[str]:
        tree = cargo(
            "tree", "-p", root, "--edges", "normal", "--all-features",
            "--target", "all", "--prefix", "none", *args,
        )
        return {line.split()[0] for line in tree.splitlines() if line.strip()}

    errors = []
    for root, allowed in ALLOWED_WORKSPACE.items():
        if root not in packages:
            errors.append(f"{root} is missing from the workspace")
            continue
        # Resolve each root separately. The whole workspace unifies features
        # such as ww3d-animation/wgpu-renderer enabled only by the client.
        names = dependencies(root)
        if root not in names:
            errors.append(f"Cargo returned no dependency tree for {root}")
            continue
        forbidden = (packages - allowed - {root}) | GRAPHICS | AUDIO
        if root == SIM and "game_engine" in names and names & AUDIO:
            # Common still pulls in native audio. Reject any additional route.
            other_paths = dependencies(root, "--prune", "game_engine")
            forbidden -= AUDIO - other_paths
        for name in sorted(names & forbidden):
            errors.append(
                f"{root} depends on {name}. Inspect with cargo tree -p {root} "
                f"--edges normal --all-features --target all -i {name}"
            )
    return errors


if __name__ == "__main__":
    failures = dependency_errors(WORKSPACE)
    for failure in failures:
        print(failure, file=sys.stderr)
    sys.exit(bool(failures))
