//! Typed bridge and scaffold continuation.

use super::{HostBridgeBehaviorRegistry, HostBridgeSpan, HostScaffoldAnim, HostScaffoldMotion};
use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BridgeRegistrySnapshot {
    pub scaffolds_created: u32,
    pub rubble_restamps: u32,
    pub splat_kills: u32,
    pub mirrors: u32,
    pub death_links: u32,
    pub die_fx: u32,
    pub die_ocl: u32,
    pub damaged_syncs: u32,
    pub spans: Vec<BridgeSpanEntrySnapshot>,
    pub tower_to_span: Vec<BridgeTowerLinkSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSpanEntrySnapshot {
    pub key: u32,
    pub span: BridgeSpanSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeTowerLinkSnapshot {
    pub tower_id: u32,
    pub span: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSpanSnapshot {
    pub object_id: ObjectId,
    pub from_left_bits: [u32; 3],
    pub from_right_bits: [u32; 3],
    pub to_left_bits: [u32; 3],
    pub to_right_bits: [u32; 3],
    pub was_rubble: bool,
    pub scaffold_present: bool,
    pub scaffold_motion_frames: u32,
    pub scaffold_ids: Vec<ObjectId>,
    pub tower_ids: [ObjectId; 4],
    pub death_frame: u32,
    pub last_body_state: u8,
    pub die_fx_fired_mask: u8,
    pub die_ocl_fired_mask: u8,
    pub scaffold_anims: Vec<BridgeScaffoldAnimSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeScaffoldAnimSnapshot {
    pub id: ObjectId,
    pub create_pos_bits: [u32; 3],
    pub rise_to_bits: [u32; 3],
    pub build_pos_bits: [u32; 3],
    pub motion: HostScaffoldMotion,
    pub lateral_speed_bits: u32,
    pub vertical_speed_bits: u32,
    pub last_pos_bits: [u32; 3],
}

impl HostBridgeBehaviorRegistry {
    pub fn snapshot(&self) -> BridgeRegistrySnapshot {
        let mut spans: Vec<_> = self
            .spans
            .iter()
            .map(|(&key, span)| BridgeSpanEntrySnapshot {
                key,
                span: span_to_snapshot(span),
            })
            .collect();
        spans.sort_unstable_by_key(|entry| entry.key);
        let mut tower_to_span: Vec<_> = self
            .tower_to_span
            .iter()
            .map(|(&tower_id, &span)| BridgeTowerLinkSnapshot { tower_id, span })
            .collect();
        tower_to_span.sort_unstable_by_key(|entry| entry.tower_id);
        BridgeRegistrySnapshot {
            scaffolds_created: self.scaffolds_created,
            rubble_restamps: self.rubble_restamps,
            splat_kills: self.splat_kills,
            mirrors: self.mirrors,
            death_links: self.death_links,
            die_fx: self.die_fx,
            die_ocl: self.die_ocl,
            damaged_syncs: self.damaged_syncs,
            spans,
            tower_to_span,
        }
    }

    pub fn from_snapshot(snapshot: &BridgeRegistrySnapshot) -> Self {
        Self {
            scaffolds_created: snapshot.scaffolds_created,
            rubble_restamps: snapshot.rubble_restamps,
            splat_kills: snapshot.splat_kills,
            mirrors: snapshot.mirrors,
            death_links: snapshot.death_links,
            die_fx: snapshot.die_fx,
            die_ocl: snapshot.die_ocl,
            damaged_syncs: snapshot.damaged_syncs,
            spans: snapshot
                .spans
                .iter()
                .map(|entry| (entry.key, span_from_snapshot(&entry.span)))
                .collect(),
            tower_to_span: snapshot
                .tower_to_span
                .iter()
                .map(|entry| (entry.tower_id, entry.span))
                .collect(),
        }
    }
}

fn vec3_bits(value: Vec3) -> [u32; 3] {
    [value.x.to_bits(), value.y.to_bits(), value.z.to_bits()]
}

fn vec3_from_bits(bits: [u32; 3]) -> Vec3 {
    Vec3::new(
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    )
}

fn scaffold_to_snapshot(row: &HostScaffoldAnim) -> BridgeScaffoldAnimSnapshot {
    BridgeScaffoldAnimSnapshot {
        id: row.id,
        create_pos_bits: vec3_bits(row.create_pos),
        rise_to_bits: vec3_bits(row.rise_to),
        build_pos_bits: vec3_bits(row.build_pos),
        motion: row.motion,
        lateral_speed_bits: row.lateral_speed.to_bits(),
        vertical_speed_bits: row.vertical_speed.to_bits(),
        last_pos_bits: vec3_bits(row.last_pos),
    }
}

fn scaffold_from_snapshot(row: &BridgeScaffoldAnimSnapshot) -> HostScaffoldAnim {
    HostScaffoldAnim {
        id: row.id,
        create_pos: vec3_from_bits(row.create_pos_bits),
        rise_to: vec3_from_bits(row.rise_to_bits),
        build_pos: vec3_from_bits(row.build_pos_bits),
        motion: row.motion,
        lateral_speed: f32::from_bits(row.lateral_speed_bits),
        vertical_speed: f32::from_bits(row.vertical_speed_bits),
        last_pos: vec3_from_bits(row.last_pos_bits),
    }
}

fn span_to_snapshot(row: &HostBridgeSpan) -> BridgeSpanSnapshot {
    BridgeSpanSnapshot {
        object_id: row.object_id,
        from_left_bits: vec3_bits(row.from_left),
        from_right_bits: vec3_bits(row.from_right),
        to_left_bits: vec3_bits(row.to_left),
        to_right_bits: vec3_bits(row.to_right),
        was_rubble: row.was_rubble,
        scaffold_present: row.scaffold_present,
        scaffold_motion_frames: row.scaffold_motion_frames,
        scaffold_ids: row.scaffold_ids.clone(),
        tower_ids: row.tower_ids,
        death_frame: row.death_frame,
        last_body_state: row.last_body_state,
        die_fx_fired_mask: row.die_fx_fired_mask,
        die_ocl_fired_mask: row.die_ocl_fired_mask,
        scaffold_anims: row
            .scaffold_anims
            .iter()
            .map(scaffold_to_snapshot)
            .collect(),
    }
}

fn span_from_snapshot(row: &BridgeSpanSnapshot) -> HostBridgeSpan {
    HostBridgeSpan {
        object_id: row.object_id,
        from_left: vec3_from_bits(row.from_left_bits),
        from_right: vec3_from_bits(row.from_right_bits),
        to_left: vec3_from_bits(row.to_left_bits),
        to_right: vec3_from_bits(row.to_right_bits),
        was_rubble: row.was_rubble,
        scaffold_present: row.scaffold_present,
        scaffold_motion_frames: row.scaffold_motion_frames,
        scaffold_ids: row.scaffold_ids.clone(),
        tower_ids: row.tower_ids,
        death_frame: row.death_frame,
        last_body_state: row.last_body_state,
        die_fx_fired_mask: row.die_fx_fired_mask,
        die_ocl_fired_mask: row.die_ocl_fired_mask,
        scaffold_anims: row
            .scaffold_anims
            .iter()
            .map(scaffold_from_snapshot)
            .collect(),
    }
}
