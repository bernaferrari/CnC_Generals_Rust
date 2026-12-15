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
        "authored_helicopter_keeps_blade_and_contact_callbacks_on_the_same_tick_after_restore",
        "authored_slow_death_flight_continues_through_save_and_first_landing",
        "authored_slow_death_sinking_infantry_uses_original_shadow_and_decal_transition",
        "physics_world_snapshot_continues_collision_bounce_and_motion",
        "saved_pending_motive_force_and_braking_continue_in_public_world_frames",
        "malformed_physics_world_load_preserves_live_receiver_and_peer",
        "direct_archive_load_stages_actual_saved_map_for_fresh_and_foreign_receivers",
        "direct_archive_bad_terrain_companion_preserves_running_foreign_world",
        "native_saved_map_reconstructs_layers_and_keeps_scaffold_continuation",
        "save_after_bridge_actor_retirement_drops_the_orphaned_span_on_load",
        "receiving_session_hag_fx_and_encoded_restore_feed_the_same_draw_observation",
        "render_limit::tests::", "render_interpolation::tests::", "receiving_terrain_motion",
    ])
    if args.gpu:
        run("game-client-rust", "internal", [
            "terrain_visual_archive::tests::", "loading_new_heightmap_discards_previous_world_shroud",
            "tree_buffer::", "terrain_visual::airflow", "terrain_visual::flow_grid", "prepared_frame::",
            "tree_material_gpu_tests", "water_tracks_gpu_tests", "surface_response_refreshes",
            "terrain_tracks::tests::", "projected_unit_shadow_tests::",
            "beach_grit_returns_to_terrain", "particle_system::integration::tests::",
            "streak_system_emits_polyline_segments_in_creation_order",
            "terrain_fog_uniform_tests::", "terrain_blend_pixel_tests::", "road_surface::",
        ], gpu=True)


if __name__ == "__main__":
    main()
