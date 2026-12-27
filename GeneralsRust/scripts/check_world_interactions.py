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
    run("generals_map", "", [
        "reject_invalid_active_bounds_and_counts_before_reserving_memory",
        "secondary_boundaries_preserve_indices_without_inflating_the_map",
    ])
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
        "profile_slot_operations_cannot_target_an_external_archive",
        "rejected_and_parallel_same_name_maps_cannot_change_the_next_save",
        "concurrent_map_extraction_publishes_complete_bytes_and_repairs_stale_cache",
        "archive_map_intent_is_owned_and_missing_authored_map_preserves_same_id_worlds",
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
        "wall_slide_uses_the_rigid_solver_before_velocity_is_published",
        "loss_of_bridge_support_wakes_a_sleeping_wreck_without_a_push",
        "released_tread_brake_moves_only_one_velocity_step",
        "forward_cells_preserve_every_candidate_and_the_rotating_window",
        "high_drag_cannot_reverse_or_accelerate_a_sliding_chunk",
        "sticking_to_ground_removes_only_normal_motion_and_allows_later_release",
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
        "worker_settings_preserve_active_construction",
        "group_attack_interrupts_only_admitted_workers_and_preserves_rejected_goals",
        "group_attack_skips_weaponless_members_and_rejects_destroyed_targets",
        "refused_ai_and_script_attacks_keep_the_player_in_charge",
        "held_passengers_respect_player_diplomacy_and_target_admission", "ability_diplomacy_",
        "unit_power_recipients_", "direct_attack_leaves_plans_on_riders_and_command_locked_units",
        "mixed_selection_carbomb_skips_rebel", "plant_approach_ignores_the_structure",
        "combat_chinook_passenger_fire_damages_nearby_enemy",
        "authored_weapon_range_tests::reached_reader_tests::garrison",
        "named_attack_area_owner_tests::", "attack_team_persist_",
        "repeat_training_", "escaping_fire_or_gas_resumes_parent_attack_move_after_reload",
        "taking_cover_remembers_the_attack_move_goal_instead_of_the_current_path",
        "dense_bow_contacts_are_exact_on_both_sides_of_the_spatial_threshold",
        "repeated_contacts_never_accelerate_a_slow_vehicle",
        "parking_pressure_reaches_nearby_hulls_but_not_a_distant_base",
        "parked_tanks_only_make_room_on_their_own_layer",
        "a_rally_point_on_a_tunnel_leads_inside_even_before_it_is_finished",
        "focus_loss_drops_mouse_capture_without_a_release_or_double_click",
        "focus_loss_cancels_pan_and_rotation_without_a_late_tap_reset",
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
