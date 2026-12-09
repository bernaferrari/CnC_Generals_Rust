use super::AiData;
use game_engine::common::crc::WordCrc;

impl AiData {
    /// C++ `TAiData::crc` (`AI.cpp:929-962`).
    pub fn write_crc(&self, crc: &mut WordCrc) {
        crc.write_f32(self.structure_seconds);
        crc.write_f32(self.team_seconds);
        crc.write_i32(self.resources_wealthy);
        crc.write_i32(self.resources_poor);
        crc.write_u32(self.force_idle_frames_count);
        crc.write_f32(self.structures_wealthy_mod);
        crc.write_f32(self.team_wealthy_mod);
        crc.write_f32(self.structures_poor_mod);
        crc.write_f32(self.team_poor_mod);
        crc.write_f32(self.team_resources_to_build);
        crc.write_f32(self.guard_inner_modifier_ai);
        crc.write_f32(self.guard_outer_modifier_ai);
        crc.write_f32(self.guard_inner_modifier_human);
        crc.write_f32(self.guard_outer_modifier_human);
        crc.write_u32(self.guard_chase_unit_frames);
        crc.write_u32(self.guard_enemy_scan_rate);
        crc.write_u32(self.guard_enemy_return_scan_rate);
        crc.write_f32(self.alert_range_modifier);
        crc.write_f32(self.aggressive_range_modifier);
        crc.write_f32(self.attack_priority_distance_modifier);
        crc.write_f32(self.max_recruit_distance);
        crc.write_f32(self.skirmish_base_defense_extra_distance);
        crc.write_f32(self.repulsed_distance);
        crc.write_bool(self.enable_repulsors);
    }
}
