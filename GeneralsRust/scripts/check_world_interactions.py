"""Run the shared contact, save continuation and presentation regressions.

Use --gpu on a native GPU host with GENERALS_ASSETS_DIR and GENERALS_BASE_DIR
pointing to the two installation roots (parents of Data). Tests use local
retail archives. Set RUSTUP_TOOLCHAIN to override the workspace toolchain.
"""
import argparse
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def run(package, features, filters, *, gpu=False):
    # A renamed test module must never silently turn a gate into a no-op.
    command = ["cargo", "test", "--locked", "-p", package, "--features", features,
               "--lib", "--", *filters, "--test-threads=1"]
    if gpu:
        command.append("--include-ignored")
    passed = set()
    with subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE, text=True) as process:
        for line in process.stdout:
            print(line, end="", flush=True)
            if line.startswith("test ") and line.rstrip().endswith(" ... ok"):
                passed.add(line.split()[1])
        if process.wait():
            sys.exit(process.returncode)
    missing = [key for key in filters if not any(key in name for name in passed)]
    if missing:
        sys.exit(f"No passing tests for {missing}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gpu", action="store_true", help="also run serial GPU readbacks")
    args = parser.parse_args()
    if args.gpu:
        for variable, archives in [
            ("GENERALS_ASSETS_DIR", ["MapsZH.big", "INIZH.big", "TexturesZH.big"]),
            ("GENERALS_BASE_DIR", ["Textures.big"]),
        ]:
            for archive in archives:
                if not os.getenv(variable) or not (Path(os.environ[variable]) / "Data" / archive).is_file():
                    parser.error(f"Set {variable} to the directory containing Data/{archive}")
    run("generals_main", "gpui-menu,network", [
        "contact_geometry::", "motion_sweep::", "world_contacts::", "world_tick::movement::tests::",
        "flight_terrain::tests::", "partition_grid_owner_tests::", "physics_death_phase_tests::",
        "render_limit::tests::", "render_interpolation::tests::", "receiving_terrain_motion",
    ])
    if args.gpu:
        run("game-client-rust", "internal", [
            "tree_buffer::", "terrain_visual::airflow", "terrain_visual::flow_grid", "prepared_frame::",
            "tree_material_gpu_tests", "water_tracks_gpu_tests", "surface_response_refreshes",
            "terrain_fog_uniform_tests::", "terrain_blend_pixel_tests::", "road_surface::",
        ], gpu=True)


if __name__ == "__main__":
    main()
