"""Run the shared contact, save continuation and presentation regressions.

Use --gpu on a native GPU host with GENERALS_ASSETS_DIR and GENERALS_BASE_DIR
pointing to the two installation roots (parents of Data). Tests use local
retail archives. Use --retail-shell for longer ShellMapMD scenarios with
GENERALS_RETAIL_CONTENT_ROOT pointing to the Zero Hour Data directory.
Set RUSTUP_TOOLCHAIN to override the workspace toolchain.
"""
import argparse
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
MAIN_FEATURES = "gpui-menu"


def run(package, features, filters, *, include_ignored=False):
    # A renamed test module must never silently turn a gate into a no-op.
    command = ["cargo", "test", "--locked", "-p", package]
    if features:
        command.extend(["--features", features])
    command.extend(["--lib", "--", *filters, "--test-threads=1"])
    if include_ignored:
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
    parser.add_argument("--retail-shell", action="store_true", help="also run ShellMapMD movement scenarios")
    args = parser.parse_args()
    if args.gpu:
        for variable, archives in [
            ("GENERALS_ASSETS_DIR", ["MapsZH.big", "INIZH.big", "TexturesZH.big"]),
            ("GENERALS_BASE_DIR", ["Textures.big", "W3D.big"]),
        ]:
            for archive in archives:
                if not os.getenv(variable) or not (Path(os.environ[variable]) / "Data" / archive).is_file():
                    parser.error(f"Set {variable} to the directory containing Data/{archive}")
    subprocess.run(
        [sys.executable, ROOT / "Code/Main/scripts/check_motion_writes.py"], check=True
    )
    run("generals_save", "", [
        "tests::", "rejects_unsupported_format_version_before_decompressing",
        "nested_options_keep_all_three_states",
    ])
    run("generals-sim", "", [
        "body::tests::", "pathfinding::", "environment::blast::", "environment::atmosphere::",
        "fire_spread::residual_heat_", "airflow::tests::", "surface_motion::tests::",
        "environment::tests::", "material::tests::", "world_rules::tests::",
    ])
    run("generals_main", MAIN_FEATURES, [
        "partition_manager::", "render_limit::tests::", "fire_and_flammability::", "world_combat::fire_spread::tests::",
        "projectile_callback_owner_tests::", "contact_geometry::", "motion_sweep::", "world_contacts::", "world_tick::movement::tests::",
        "velocity_limits_and_stop_use_the_rigid_solver_between_pose_updates",
        "motion_overflow_rejects_before_replacing_the_receiving_world",
        "save_uses_live_rigid_motion_and_rejects_conflicting_copies",
        "world_motion_and_exact_march_tick_survive_repeated_saves",
        "shell_keeps_the_exact_flight_cursor_and_bonuses_after_reload",
        "midflight_shell_resumes_at_the_same_position_and_hits_on_the_same_tick",
        "authored_neutron_shell_reaches_the_same_impact_after_load",
        "uranium_shell_upgrade_is_owner_scoped_at_launch_in_flight_and_after_load",
        "pending_shell_bonus_after_load_waits_for_receiving_materialization_phase",
        "field_lifetime_owner_tests::", "field_expiry_observes_earliest_timer",
        "saved_phase_lists_and_queued_effects_resume_without_redrawing",
        "both_control_rod_credits_survive_save_capture_and_deferred_removal",
        "control_rod_modules_credit_only_the_slots_that_ran",
        "moving_above_the_authored_threshold_reveals",
        "wall_rebound_uses_a_world_speed_floor_before_stiffness",
        "vision_floor_tests::", "world_tick::crowd::", "world_tick::doorways::tests::", "world_objects::hotkey_squads::",
        "snapshot::pending_commands::", "paused_pending_commands_survive_quicksave_once_and_in_fifo_order",
        "modern_orders::continuation::", "opponent_behavior_tests::", "visible_inventory_keeps_every_seat",
        "blueprint_save_reunites_queued_factory_and_jobs_and_rejects_other_players",
        "native_v1_blueprints_roundtrip_and_clear_on_same_slot_overwrite",
        "native_v1_requires_explicit_order_and_blueprint_state", "blueprint_rejects_corrupt_",
        "malformed_path_nodes_reject_before_world_replacement",
        "incomplete_world_runtime_cannot_silently_erase_orders_or_match_state",
        "landing_and_skid_share_one_hit_history_regardless_of_impact_order",
        "signed_braking_respects_chassis_and_walker_stopping_limits",
        "hover_forward_and_thrust_brake_for_either_authored_sign",
        "queued_attack_rechecks_captured_and_allied_targets_before_forwarding",
        "physical_release_preserves_other_shift_and_ends_the_original_remapped_hold",
        "camouflage_attack_breaks_and_idle_recloaks", "disguise_copies_already_disguised_template",
        "factory_exit_respects_alliances_floors_and_active_destinations",
        "long_chassis_reaches_a_low_bridge_from_either_bank_without_clipping_its_rails",
        "a_shock_and_a_motor_at_equal_speed_throw_the_same_spray",
        "game_logic::atmosphere::tests::", "game_logic::reactions::tests::",
        "world_tick::shock::scheduling_tests::", "team_guard_at_an_off_grid_post",
        "live_flight_tests::", "aircraft_goal_ownership::", "physics_visual_host_tests::",
        "landing_checks_ground_goals_without_the_previous_routes_ignore",
        "shell_named_exit_orders_a_busy_airborne_chinook_to_land_before_riders_exit",
        "live_host_chinooks_cross_after_restore", "authored_aircraft_save_load_continues_owned_goal_changes",
        "flight_terrain::tests::", "grid_flight::tests::", "group_destination_owner::",
        "ground_surface_", "world_stress_synthetic_", "logic_crc_tests::", "presentation_frame::environment::",
        "presentation_frame::surface_contact::",
        "ground_shortcuts_use_the_march_segment", "partition_find_position::tests::", "live_host_chinooks_unstack_landing_dest", "live_host_chinooks_pass_and_resume_opposing_routes",
        "world_save::bridge_owner_tests::", "partition_grid_owner_tests::", "physics_death_phase_tests::",
        "authored_helicopter_keeps_blade_and_contact_callbacks_on_the_same_tick_after_restore",
        "authored_slow_death_flight_continues_through_save_and_first_landing",
        "a_dead_mans_ground_decal_fades_the_same_after_loading",
        "enhanced_slow_death_leaves_a_body_that_never_sinks_or_fades",
        "physics_world_snapshot_continues_collision_bounce_and_motion",
        "saved_pending_motive_force_and_braking_continue_in_public_world_frames",
        "malformed_physics_world_load_preserves_live_receiver_and_peer",
        "direct_archive_load_stages_actual_saved_map_for_fresh_and_foreign_receivers",
        "direct_archive_bad_terrain_companion_preserves_running_foreign_world",
        "native_saved_map_reconstructs_layers_and_keeps_scaffold_continuation",
        "save_after_bridge_actor_retirement_drops_the_orphaned_span_on_load",
        "particle_camera::tests::", "receiving_session_hag_fx_and_encoded_restore_feed_the_same_draw_observation",
        "street_tests::", "ground_rebound_tests::", "owned_shock_damage_tests::", "footing_tests::", "stride_fallback::tests::", "collapse_dust::tests::", "physical_consequences::tests::", "crash_skid::tests::", "flight_attitude_host::tests::", "world_scenarios::", "ground_contacts_", "render_interpolation::tests::", "receiving_terrain_motion",
    ])
    if args.retail_shell:
        run("generals_main", MAIN_FEATURES, [
            "retail_ground_surface_keeps_beach_and_paving_in_the_saved_world",
            "retail_shell_battleship_keeps_hull_orientation_while_bombarding",
            "retail_artillery_releases_authored_shells_and_damages_the_target",
            "lone_eagle_church_route", "lone_eagle_snow_departure", "retail_shell_transport_wake",
            "retail_shell_beach_motion", "retail_shell_uses_size_for_decorative_stone_contacts",
            "retail_shell_flung_infantry_keep_shadow_until_sinking",
            "retail_shell_chinook_unloads_all_four_riders_before_script_deletes_it",
            "retail_shell_patrol_helicopters_keep_their_hulls_upright",
            "retail_shell_rotors_lift_spray_from_water_above_the_bed",
        ], include_ignored=True)
    if args.gpu:
        run("generals_main", MAIN_FEATURES, [
            "retail_truck_dozer_binds_authored_track_and_loads_original_dds",
        ], include_ignored=True)
        run("ww3d-renderer-3d", "", [
            "scene_choices_and_jitter_are_independent",
            "scene_depth_bloom_and_history_affect_only_the_requested_frames",
            "scene_finish_filters_before_overlay_and_expires_after_one_frame",
        ], include_ignored=True)
        run("game-client-rust", "internal", [
            "physical_hits_survive_decal_deduplication", "terrain_visual_archive::tests::", "loading_new_heightmap_discards_previous_world_shroud",
            "tree_buffer::", "terrain_visual::airflow", "terrain_visual::flow_grid", "prepared_frame::",
            "tree_material_gpu_tests", "water_tracks_gpu_tests", "surface_response_refreshes",
            "ground_memory_gpu_tests", "ground_memory::tests::", "terrain_fog_uniform_tests::",
            "terrain_tracks::tests::", "projected_unit_shadow_tests::",
            "overlapping_impacts_share_coverage", "coincident_shard_showers", "fire_glow_reaches_airborne_particles", "hot_ground_lifts_and_lights_smoke", "beach_grit_returns_to_terrain", "particle_system::integration::tests::",
            "streak_system_emits_polyline_segments_in_creation_order",
            "terrain_fog_uniform_tests::", "terrain_blend_pixel_tests::", "road_surface::",
        ], include_ignored=True)
    run("game-client-rust", "internal", ["physics_visual::flight_attitude::tests::"])


if __name__ == "__main__":
    main()
