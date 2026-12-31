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
    "ww3d-assets": {"ww3d-core"},
    "generals_presentation": {DOMAIN},
    "generals-three-transport": {DOMAIN, "generals_presentation"},
    SIM: {
        DOMAIN, "generals_map", "ww3d-collision", "game_engine",
        # Common's current CPU-side support libraries.
        "eac_compression", "generals_compression", "lzh_compression",
        "generals_fx", "ww3d-animation", "ww3d-core",
    },
}
GPU = {
    "wgpu", "wgpu-core", "wgpu-hal", "wgpu-types",
    "ww3d-renderer-3d", "ww3d-gpu", "ww3d-engine", "ww3d-geometry",
}
GRAPHICS = GPU | {"winit", "gpui", "gpui-kit"}
# Main still uses winit input types. Neither production host needs a GPU.
HEADLESS_FORBIDDEN = GPU | {"game-client-rust", "gpui", "gpui-kit"}
AUDIO = {"rodio", "cpal"}
# The wasm client enables browser-audio through Common, even in reduced
# builds. Resolve desktop triples together so CI catches OS-specific edges.
DESKTOP_TARGETS = (
    "aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu",
)


def dependency_errors(workspace: Path) -> list[str]:
    def cargo(*args: str) -> str:
        return subprocess.check_output(
            ["cargo", *args, "--locked", "--color", "never"], cwd=workspace, text=True
        )

    metadata = json.loads(cargo("metadata", "--format-version", "1", "--no-deps"))
    packages = {package["name"] for package in metadata["packages"]}

    def dependencies(root: str, *features: str, targets=("all",)) -> set[str]:
        tree = cargo(
            "tree", "-p", root, "--edges", "normal", *features, "--prefix", "none",
            *(arg for target in targets for arg in ("--target", target)),
        )
        return {line.split()[0] for line in tree.splitlines() if line.strip()}

    errors = []
    for root, allowed in ALLOWED_WORKSPACE.items():
        if root not in packages:
            errors.append(f"{root} is missing from the workspace")
            continue
        # Resolve each root separately. The whole workspace unifies features
        # such as ww3d-animation/wgpu-renderer enabled only by the client.
        names = dependencies(root, "--all-features")
        if root not in names:
            errors.append(f"Cargo returned no dependency tree for {root}")
            continue
        forbidden = (packages - allowed - {root}) | GRAPHICS | AUDIO
        for name in sorted(names & forbidden):
            errors.append(
                f"{root} depends on {name}. Inspect with cargo tree -p {root} "
                f"--edges normal --all-features --target all -i {name}"
            )
    # These production entry points can emit audio events but never open
    # output devices. Resolve each separately to avoid client feature grants.
    for root, flags in (
        ("gamelogic", ()),
        ("generals_main", ("--no-default-features",)),
        ("generals-three-bridge", ()),
    ):
        if root not in packages:
            continue
        names = dependencies(root, *flags, targets=DESKTOP_TARGETS)
        for name in sorted(names & AUDIO):
            command = " ".join((root, *flags))
            errors.append(f"{command} depends on {name} on native targets")
    # The native client is the primary engine. Its normal dependency graph
    # must never require the experimental HTTP/WebSocket host or protocol.
    if "generals_main" in packages:
        for name in sorted(dependencies("generals_main", "--all-features") & {"generals-three-bridge", "generals-three-transport"}):
            errors.append(f"generals_main depends on {name}")
        # Dev fixtures deliberately use client types. Real match executables
        # must parse every retail module without linking those constructors.
        reduced = dependencies("generals_main", "--no-default-features")
        for name in sorted(reduced & HEADLESS_FORBIDDEN):
            errors.append(f"generals_main --no-default-features depends on {name}")
    # Resolve the bridge as its own root, including indirect feature grants.
    # Only fixtures may stage arbitrary worlds. The server submits commands.
    if "generals-three-bridge" in packages:
        # Reject even unselected direct graphics dependencies. winit is still
        # allowed indirectly through Main's input types.
        bridge = next(p for p in metadata["packages"] if p["name"] == "generals-three-bridge")
        direct = {dep["name"] for dep in bridge["dependencies"] if dep["kind"] is None}
        for name in sorted(direct & GRAPHICS):
            errors.append(f"generals-three-bridge directly depends on {name}")
        tree = cargo(
            "tree", "-p", "generals-three-bridge", "--edges", "normal",
            "--all-features", "--target", "all", "--prefix", "none",
            "--format", "{p}|{f}",
        )
        # Native ControlBar is a parity oracle for tests only.
        resolved = {line.split()[0] for line in tree.splitlines() if line.strip()}
        for name in sorted((resolved & HEADLESS_FORBIDDEN) - (direct & GRAPHICS)):
            errors.append(f"generals-three-bridge depends on {name} outside tests")
        for line in tree.splitlines():
            package, _, features = line.partition("|")
            if package.startswith("generals_main ") and "scenario-authoring" in features.split(","):
                errors.append("generals-three-bridge enables scenario-authoring outside tests")
                break
    return errors


if __name__ == "__main__":
    failures = dependency_errors(WORKSPACE)
    for failure in failures:
        print(failure, file=sys.stderr)
    sys.exit(bool(failures))
