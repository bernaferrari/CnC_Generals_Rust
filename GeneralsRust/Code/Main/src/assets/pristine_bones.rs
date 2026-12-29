//! Device-independent original logical-condition pristine pose queries.
use crate::assets::ini_parser::ACBIT_PRISTINE_BONE_POS_IN_FINAL_FRAME;
use crate::assets::{AuthoredDrawModel, W3DModel, W3dAnimationBinding, W3dRenderObjectPrototypeKind};

/// The same immutable decoded-model kernel serves native and headless owners.
/// No installed HAnim, recoil, world transform or GPU object is consulted.
pub(crate) fn model_pristine_bone_transforms(
    model: &W3DModel,
    selected: &AuthoredDrawModel,
    binding: Option<&W3dAnimationBinding>,
    scale: f32,
    prefix: &str,
    start: i32,
    limit: usize,
) -> Result<Vec<glam::Mat4>, String> {
    if !scale.is_finite() || start < 0 {
        return Err("invalid pristine pose source".into());
    }
    if prefix.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let frame = if selected.flags & (1 << ACBIT_PRISTINE_BONE_POS_IN_FINAL_FRAME) != 0 {
        match binding {
            Some(binding) => model
                .animation_binding_metadata(binding)
                .filter(|(frames, _)| *frames != 0)
                .map(|(frames, _)| (frames - 1) as f32)
                .ok_or_else(|| "pristine final animation frame unavailable".to_owned())?,
            None => 0.,
        }
    } else {
        0.
    };
    let mut out = Vec::new();
    let mut globals = None;
    let scale = glam::Mat4::from_scale(glam::Vec3::splat(scale));
    let unavailable = |error| format!("pristine source hierarchy unavailable: {error:?}");
    let end = if start == 0 { 0 } else { 99 };
    for index in start..=end {
        if out.len() >= limit.min(64) {
            break;
        }
        let name = if index == 0 {
            prefix.to_owned()
        } else {
            format!("{prefix}{index:02}")
        };
        let Some(bone_index) = model
            .source_named_bone_index(&name)
            .map_err(unavailable)?
        else {
            break;
        };
        // Sample the exact source pose once, after the first successful name
        // lookup. A mesh with no matching bone needs no hierarchy evaluation.
        let transforms = match globals {
            Some(ref transforms) => transforms,
            None => globals.insert(
                model
                    .source_controlled_hierarchy_transforms(binding, frame, 1.0, &[])
                    .map_err(unavailable)?,
            ),
        };
        let local =
            W3DModel::checked_source_bone_transform(transforms, bone_index).map_err(unavailable)?;
        out.push(scale * local);
    }
    Ok(out)
}

/// Immutable model-selection inputs borrowed for one pristine bone query.
pub(crate) struct PristineBoneSource<'a> {
    pub drawings: &'a crate::game_logic::thing::ReceivingDrawModels,
    pub condition_bits: u128,
    pub mesh_scale: f32,
}

use super::models::Barrel;

/// Absence of a resident asset is temporary. An inspected model without
/// articulated geometry is a valid, cacheable result.
pub(crate) enum GunProbe {
    Pending,
    Ready(Option<Barrel>),
}

#[derive(Eq, PartialEq, Hash)]
pub(super) struct GunBinding {
    model: String,
    yaw: String,
    pitch: Option<String>,
    recoil: Option<String>,
}

impl GunBinding {
    fn from_draw(draw: &AuthoredDrawModel, alternate: bool, weapons: u32) -> Option<Self> {
        let turret = &draw.primary_turret;
        let (yaw, pitch) = if alternate {
            if !turret.alternate_fields_valid { return None; }
            (&turret.alternate_yaw_bone, &turret.alternate_pitch_bone)
        } else {
            (&turret.yaw_bone, &turret.pitch_bone)
        };
        let mask = if weapons == 0 { 1 << u32::from(alternate) } else { weapons };
        Some(Self {
            yaw: yaw.clone()?,
            model: draw.model_key.clone(),
            pitch: pitch.clone(),
            recoil: (0..3).filter(|&slot| mask & (1 << slot) != 0)
                .find_map(|slot| draw.weapon_bone_bindings.slot(slot)?.recoil_bone_base.clone()),
        })
    }

    fn measure(&self, assets: &super::AssetManager) -> GunProbe {
        let prototype = assets.cached_w3d_render_object_prototype(&self.model);
        let Some(model) = prototype.as_ref()
            .and_then(|p| assets.cached_w3d_render_object_source_model(p))
            .or_else(|| assets.get_cached_model_ref(&self.model))
        else { return GunProbe::Pending };
        GunProbe::Ready(model.barrel(&self.yaw, self.pitch.as_deref(), self.recoil.as_deref(), 1.))
    }
}

impl GunProbe {
    fn instance(self, draw: &AuthoredDrawModel, scale: f32, alternate: bool) -> Self {
        let Self::Ready(Some(mut gun)) = self else { return self };
        if !scale.is_finite() || scale <= 0. { return Self::Ready(None) }
        gun.pivot *= scale;
        gun.hinge *= scale;
        gun.center *= scale;
        gun.half *= scale;
        let t = &draw.primary_turret;
        gun.art_angles = if alternate {
            (t.alternate_yaw_art_angle_radians(), t.alternate_pitch_art_angle_radians())
        } else {
            (t.yaw_art_angle_radians(), t.pitch_art_angle_radians())
        };
        Self::Ready(Some(gun))
    }
}

/// Device-independent content capability borrowed from the driving session.
/// Missing authored assets are errors; an empty result means a genuine bone miss.
pub(crate) trait PristineBoneAssets {
    fn barrel_bounds(&self, _draw: &AuthoredDrawModel, _scale: f32, _alternate: bool, _weapons: u32) -> GunProbe { GunProbe::Ready(None) }
    fn pristine_bone_transforms(
        &self,
        source: &crate::game_logic::NativeSlaveSource,
        prefix: &str,
        start: i32,
        limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        self.pristine_bones_for_draws(
            &PristineBoneSource {
                drawings: source.receiving_draw_models.as_ref(),
                condition_bits: source.condition_bits,
                mesh_scale: source.mesh_scale,
            },
            prefix,
            start,
            limit,
        )
    }
    fn pristine_bones_for_draws(
        &self,
        source: &PristineBoneSource<'_>,
        prefix: &str,
        start: i32,
        limit: usize,
    ) -> Result<Vec<glam::Mat4>, String>;
    /// Resolve a particular selected ObjectDraw module rather than searching
    /// the Drawable's whole ordered Draw roster.
    fn pristine_bones_for_selected_draw(
        &self,
        _draw: &AuthoredDrawModel,
        _scale: f32,
        _prefix: &str,
        _start: i32,
        _limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        Err("receiving asset service cannot query a selected Draw".into())
    }
}
impl PristineBoneAssets for crate::assets::AssetManager {
    fn barrel_bounds(&self, draw: &AuthoredDrawModel, scale: f32, alternate: bool, weapons: u32) -> GunProbe {
        let Some(key) = GunBinding::from_draw(draw, alternate, weapons) else { return GunProbe::Ready(None) };
        key.measure(self).instance(draw, scale, alternate)
    }
    fn pristine_bones_for_selected_draw(
        &self, draw: &AuthoredDrawModel, scale: f32, prefix: &str, start: i32, limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        if !scale.is_finite() || start < 0 {
            return Err("invalid pristine pose source".into());
        }
        if draw.model_key.is_empty() || prefix.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let prototype = self.cached_w3d_render_object_prototype(&draw.model_key)
            .ok_or_else(|| format!("pristine authored prototype unavailable: {}", draw.model_key))?;
        // Null3DObjClass inherits the base zero-bone lookup, even if the
        // selected state supplies an animation intended for an HLOD.
        if matches!(prototype.kind(), W3dRenderObjectPrototypeKind::Null { .. }) {
            return Ok(Vec::new());
        }
        let model = self.cached_w3d_render_object_source_model(&prototype)
            .ok_or_else(|| "pristine prototype lost its receiving decoded model".to_owned())?;
        let binding = match draw.animations.first() {
            Some(animation) => Some(self.cached_w3d_draw_animation_binding(model, &animation.name)
                .ok_or_else(|| "pristine authored animation binding unavailable".to_owned())?),
            None => None,
        };
        model_pristine_bone_transforms(model, draw, binding.as_ref(), scale, prefix, start, limit)
    }

    fn pristine_bones_for_draws(
        &self,
        source: &PristineBoneSource<'_>,
        prefix: &str,
        start: i32,
        limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        if !source.mesh_scale.is_finite() || start < 0 {
            return Err("invalid pristine pose source".into());
        }
        if prefix.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let models = source.drawings.object_draws(source.condition_bits)
            .map_err(|_| "unsupported receiving pristine Draw state".to_owned())?;
        let mut out = Vec::new();
        for selected in models.iter() {
            if out.len() >= limit {
                break;
            }
            out.extend(self.pristine_bones_for_selected_draw(
                selected,
                source.mesh_scale,
                prefix,
                start,
                limit - out.len(),
            )?);
        }
        Ok(out)
    }
}

// Only cache successful samples of immutable registered sources, including
// successful empty bone ranges. Missing providers/animations can arrive later.
// A fixed number of slots bounds the cost of unusual mod prefixes and scales.
pub(super) type PristinePoses = game_engine::common::fast_hash::FxHashMap<u16, PristineSample>;

pub(super) struct PristineSample {
    model: String,
    clip: Option<String>,
    prefix: String,
    sample: (u32, bool, i32, usize),
    transforms: Vec<glam::Mat4>,
}

fn load_pristine_draw(
    assets: &mut crate::assets::AssetManager,
    draw: &AuthoredDrawModel,
    scale: f32,
    prefix: &str,
    start: i32,
    limit: usize,
) -> Result<Vec<glam::Mat4>, String> {
    if draw.model_key.is_empty() || prefix.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    use std::hash::BuildHasher;
    let clip = draw.animations.first().map(|a| a.name.as_str());
    let sample = (
        scale.to_bits(),
        draw.flags & (1 << ACBIT_PRISTINE_BONE_POS_IN_FINAL_FRAME) != 0,
        start,
        limit.min(64),
    );
    let slot = (game_engine::common::fast_hash::FxBuildHasher.hash_one((
        draw.model_key.as_str(),
        clip,
        prefix,
        sample,
    )) & 1023) as u16;
    if let Some(hit) = assets.pristine_poses.get(&slot)
        && hit.sample == sample && hit.model == draw.model_key
        && hit.clip.as_deref() == clip && hit.prefix == prefix
    {
        return Ok(hit.transforms.clone());
    }
    let prototype = assets
        .resolve_w3d_render_object_prototype_blocking_result(&draw.model_key)?;
    if matches!(prototype.kind(), W3dRenderObjectPrototypeKind::Null { .. }) {
        return Ok(Vec::new());
    }
    if let Some(animation) = draw.animations.first()
        && !assets.prewarm_w3d_prototype_animation_binding(&prototype, &animation.name)
    {
        return Err(format!(
            "pristine authored animation unavailable: {}",
            animation.name
        ));
    }
    let transforms = assets.pristine_bones_for_selected_draw(draw, scale, prefix, start, limit)?;
    assets.pristine_poses.insert(slot, PristineSample {
        model: draw.model_key.clone(),
        clip: clip.map(str::to_owned),
        prefix: prefix.to_owned(),
        sample,
        transforms: transforms.clone(),
    });
    Ok(transforms)
}

/// Borrow the application's actual archive/decoded-content service for one
/// synchronous query. Its mutex protects real asset-loader concurrency. The
/// guard ends before returning transforms and before gameplay callbacks run.
impl PristineBoneAssets for std::sync::Mutex<crate::assets::AssetManager> {
    fn barrel_bounds(&self, draw: &AuthoredDrawModel, scale: f32, alternate: bool, weapons: u32) -> GunProbe {
        let Some(key) = GunBinding::from_draw(draw, alternate, weapons) else { return GunProbe::Ready(None) };
        let Ok(mut assets) = self.lock() else { return GunProbe::Pending };
        // Never do archive I/O on the combat tick. Share one unscaled
        // measurement across vehicles, regardless of team, size or pose.
        let shape = if let Some(&shape) = assets.gun_shapes.get(&key) {
            shape
        } else {
            let GunProbe::Ready(shape) = key.measure(&assets) else { return GunProbe::Pending };
            assets.gun_shapes.insert(key, shape);
            shape
        };
        GunProbe::Ready(shape).instance(draw, scale, alternate)
    }
    fn pristine_bones_for_selected_draw(
        &self, draw: &AuthoredDrawModel, scale: f32, prefix: &str, start: i32, limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        if !scale.is_finite() || start < 0 {
            return Err("invalid pristine pose source".into());
        }
        let mut assets = self.lock().map_err(|_| "receiving pristine asset service poisoned".to_owned())?;
        load_pristine_draw(&mut assets, draw, scale, prefix, start, limit)
    }

    fn pristine_bones_for_draws(
        &self,
        source: &PristineBoneSource<'_>,
        prefix: &str,
        start: i32,
        limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        if !source.mesh_scale.is_finite() || start < 0 {
            return Err("invalid pristine pose source".into());
        }
        if prefix.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let mut assets = self
            .lock()
            .map_err(|_| "receiving pristine asset service poisoned".to_owned())?;
        let models = source.drawings.object_draws(source.condition_bits)
            .map_err(|_| "unsupported receiving pristine Draw state".to_owned())?;
        let mut out = Vec::new();
        // Drawable.cpp:750–769 visits draws in order until the requested
        // number of bones is filled. Only those draws need assets loaded.
        for selected in models.iter() {
            if out.len() >= limit {
                break;
            }
            out.extend(load_pristine_draw(
                &mut assets,
                selected,
                source.mesh_scale,
                prefix,
                start,
                limit - out.len(),
            )?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::ini_parser::AuthoredDrawAnimation;
    use crate::assets::models::test_animation::{motion, raw_animation};
    use crate::assets::{W3dHierarchy, W3dHlod, W3dHlodLod, W3dPivot};

    #[test]
    fn builtin_null_is_resident_without_an_archive_and_supplies_no_bones() {
        use crate::assets::models::W3dNullProto;

        let mut manager = crate::assets::AssetManager::new().unwrap();
        manager.archive_file_system_mut().set_local_search_roots(Vec::new());
        let prototype = manager.cached_w3d_render_object_prototype("nUlL").unwrap();
        assert_eq!(prototype.full_name(), "NULL");
        assert_eq!(prototype.source_file_stem(), "");
        assert_eq!(prototype.kind(), W3dRenderObjectPrototypeKind::Null { null_index: 0 });
        let object = manager.cached_w3d_render_object_source_model(&prototype).unwrap();
        assert!(object.meshes.is_empty());
        assert_eq!(object.bounding_box_min, glam::Vec3::splat(-0.1));
        assert_eq!(object.bounding_box_max, glam::Vec3::splat(0.1));
        assert_eq!(manager.load_w3d_model("Null").unwrap().name, "NULL");
        assert_eq!(futures::executor::block_on(manager.load_w3d_model_async("null")).unwrap().name, "NULL");
        assert_eq!(futures::executor::block_on(manager.load_cnc_model("NULL")).unwrap().name, "NULL");

        let mut authored = W3DModel::new("NullArchive".into());
        authored.nulls.extend(["NULL", "NULL.Authored"].map(|name| W3dNullProto { name: name.into() }));
        manager.admit_test_w3d_source("NULL", authored);
        assert_eq!(manager.resolve_w3d_render_object_prototype_blocking("NULL"), Some(prototype.clone()));
        assert_eq!(manager.cached_w3d_render_object_prototype("NULL.Authored").unwrap().source_file_stem(), "NULL");
        manager.clear_caches();
        assert_eq!(manager.cached_w3d_render_object_prototype("NULL"), Some(prototype));

        let assets = std::sync::Mutex::new(manager);
        let draw = AuthoredDrawModel {
            model_key: "NULL".into(),
            animations: vec![AuthoredDrawAnimation {
                name: "Unused.Absent".into(),
                is_idle: false,
                distance_covered_token: None,
            }],
            ..Default::default()
        };
        assert!(assets.pristine_bones_for_selected_draw(&draw, 1.0, "muzzle", 1, 1).unwrap().is_empty());
        let mut missing = draw;
        missing.model_key = "MissingMesh".into();
        assert!(assets.pristine_bones_for_selected_draw(&missing, 1.0, "muzzle", 1, 1).is_err());
    }

    #[test]
    fn gun_probe_recovers_after_admission_and_shares_unscaled_bounds() {
        let mut manager = crate::assets::AssetManager::new().unwrap();
        manager.archive_file_system_mut().set_local_search_roots(Vec::new());
        manager.archive_file_system_mut()
            .load_big_file(crate::fixture_content::retail_base_w3d_archive()).unwrap();
        let assets = std::sync::Mutex::new(manager);
        let mut draw = AuthoredDrawModel { model_key: "AVLeopard".into(), ..Default::default() };
        draw.primary_turret.yaw_bone = Some("TURRET".into());
        draw.primary_turret.pitch_bone = Some("BARREL01".into());
        assert!(matches!(assets.barrel_bounds(&draw, 1., false, 1), GunProbe::Pending));
        {
            let mut manager = assets.lock().unwrap();
            assert!(manager.gun_shapes.is_empty());
            manager.resolve_w3d_render_object_prototype_blocking("AVLeopard").unwrap();
        }
        let GunProbe::Ready(Some(first)) = assets.barrel_bounds(&draw, 1., false, 1) else { panic!() };
        draw.primary_turret.yaw_art_angle_radians_bits = 0.25_f32.to_bits();
        let GunProbe::Ready(Some(second)) = assets.barrel_bounds(&draw, 2., false, 1) else { panic!() };
        assert_eq!(second.half, first.half * 2.);
        assert_eq!(second.art_angles.0, 0.25);
        draw.primary_turret.alternate_yaw_bone = draw.primary_turret.yaw_bone.take();
        draw.primary_turret.alternate_pitch_bone = draw.primary_turret.pitch_bone.take();
        draw.primary_turret.alternate_yaw_art_angle_radians_bits = 0.75_f32.to_bits();
        let GunProbe::Ready(Some(alt)) = assets.barrel_bounds(&draw, 1., true, 2) else { panic!() };
        assert_eq!(alt.half, first.half);
        assert_eq!(alt.art_angles.0, 0.75);
        draw.primary_turret.yaw_bone = draw.primary_turret.alternate_yaw_bone.take();
        assert_eq!(assets.lock().unwrap().gun_shapes.len(), 1);
        assets.lock().unwrap().clear_caches();
        assert!(matches!(assets.barrel_bounds(&draw, 1., false, 1), GunProbe::Pending));
    }

    #[test]
    fn retail_patriot_muzzle_loads_from_archive_on_cold_selected_draw_query() {
        let archive = crate::fixture_content::retail_base_w3d_archive();
        let mut manager = crate::assets::AssetManager::new().unwrap();
        manager.archive_file_system_mut().set_local_search_roots(Vec::new());
        manager.archive_file_system_mut().load_big_file(archive)
            .expect("retail base W3D archive");
        assert!(manager.cached_w3d_render_object_prototype("ABPatriot").is_none());
        assert!(manager.get_cached_model_ref("ABPatriot").is_none());

        let assets = std::sync::Mutex::new(manager);
        // FactionBuilding.ini's pristine Patriot Draw selects ABPatriot and
        // names WeaponA as its PRIMARY launch-bone base.
        let draw = AuthoredDrawModel {
            model_key: "ABPatriot".into(),
            ..Default::default()
        };
        let bones = assets
            .pristine_bones_for_selected_draw(&draw, 1.0, "WeaponA", 1, 1)
            .expect("retail muzzle query must load its own source");
        assert_eq!(bones.len(), 1);
        // Sum of the retail ROOTTRANSFORM/CHASSIS/TURRET01/TURRETEL/
        // WEAPONA01 translations, in source C++ Z-up coordinates.
        let expected = glam::Vec3::new(0.193_172, 1.700_902, 14.466_129);
        assert!((bones[0].w_axis.truncate() - expected).length() < 0.001);
        assert_eq!(assets.pristine_bones_for_selected_draw(&draw, 1.0, "WeaponA", 1, 1).unwrap(), bones);
        let scaled = assets.pristine_bones_for_selected_draw(&draw, 2.0, "WeaponA", 1, 1).unwrap();
        assert!((scaled[0].w_axis.truncate() - 2. * expected).length() < 0.002);
        let mut manager = assets.lock().unwrap();
        assert!(manager.cached_w3d_render_object_prototype("ABPatriot").is_some());
        assert!(manager.get_cached_model_ref("ABPatriot").is_none());
        assert!(!manager.pristine_poses.is_empty());
        manager.clear_caches();
        assert!(manager.pristine_poses.is_empty());
    }

    #[test]
    fn retail_infantry_pristine_pose_resolves_its_separate_named_hierarchy() {
        let mut assets = crate::assets::AssetManager::new().unwrap();
        assets.archive_file_system_mut().set_local_search_roots(Vec::new());
        assets
            .archive_file_system_mut()
            .load_big_file(crate::fixture_content::retail_base_w3d_archive())
            .unwrap();

        let assets = std::sync::Mutex::new(assets);
        for (model_key, hierarchy, animation) in [
            ("UIRGrd_SKN", "UIRGrd_SKL", "UIRGrd_SKL.UIRGrd_RNB"),
            ("UITunF_SKN", "UITunF_SKL", "UITunF_SKL.UITunF_WKA"),
        ] {
            let draw = AuthoredDrawModel {
                model_key: model_key.into(),
                animations: vec![AuthoredDrawAnimation {
                    name: animation.into(),
                    is_idle: false,
                    distance_covered_token: None,
                }],
                ..Default::default()
            };
            let transforms = assets
                .pristine_bones_for_selected_draw(&draw, 1.0, "Muzzle", 1, 1)
                .expect("strict prototype must load its real HTree and HAnim");
            assert_eq!(transforms.len(), 1);
            assert!(transforms[0].w_axis.truncate().is_finite());

            let manager = assets.lock().unwrap();
            let prototype = manager.cached_w3d_render_object_prototype(model_key).unwrap();
            let exact = manager.cached_w3d_render_object_source_model(&prototype).unwrap();
            assert!(exact.hierarchy.as_ref().unwrap().name.eq_ignore_ascii_case(hierarchy));
            assert!(manager.cached_w3d_draw_animation_binding(exact, animation).is_some());
            assert!(manager.get_cached_model_ref(model_key).is_none());
        }
    }

    #[test]
    fn selected_draw_uses_prototype_source_for_animation_without_presentation_cache() {
        let mut model = W3DModel::new("MISSILE_TEST".into());
        let pivot = |name: &str, parent_idx, translation| W3dPivot {
            name: name.into(),
            parent_idx,
            translation,
            euler_angles: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        };
        model.hierarchy = Some(W3dHierarchy {
            name: "MISSILE_RIG".into(),
            pivots: vec![
                pivot("ROOT", u32::MAX, [0.0; 3]),
                pivot("MUZZLE01", 0, [0.0; 3]),
                pivot("MUZZLE02", 1, [0.0, 3.0, 0.0]),
                pivot("MUZZLE04", 0, [30.0, 0.0, 0.0]),
            ],
            pivot_fixups: Vec::new(),
        });
        model.hlods.push(W3dHlod {
            version: 0,
            name: "MISSILE_TEST".into(),
            hierarchy_name: "MISSILE_RIG".into(),
            lods: vec![W3dHlodLod { max_screen_size: 1.0, subobjects: Vec::new() }],
            aggregates: None,
            proxies: None,
            has_unrendered_aggregates: false,
            has_invalid_trailing_records: false,
        });
        model.animations.push(raw_animation(
            "FIRE", "MISSILE_RIG", 2, 30,
            vec![motion(1, 0, 0, 1, vec![0.0, 17.0])], Vec::new(),
        ));
        let mut manager = crate::assets::AssetManager::new().unwrap();
        manager.admit_test_w3d_source("MISSILE_TEST", model);
        assert!(manager.get_cached_model_ref("MISSILE_TEST").is_none());
        let assets = std::sync::Mutex::new(manager);
        let draw = AuthoredDrawModel {
            model_key: "MISSILE_TEST".into(),
            animations: vec![AuthoredDrawAnimation {
                name: "MISSILE_RIG.FIRE".into(),
                is_idle: false,
                distance_covered_token: None,
            }],
            flags: 1 << ACBIT_PRISTINE_BONE_POS_IN_FINAL_FRAME,
            ..Default::default()
        };
        let bones = assets.pristine_bones_for_selected_draw(&draw, 1.0, "MUZZLE", 1, 1).unwrap();
        assert_eq!(bones.len(), 1);
        assert!((bones[0].w_axis.x - 17.0).abs() < 0.001);
        let series = assets
            .pristine_bones_for_selected_draw(&draw, 2.0, "muzzle", 1, 4)
            .unwrap();
        assert_eq!(series.len(), 2, "stop at the missing MUZZLE03");
        assert_eq!(series[0].w_axis.truncate(), glam::Vec3::new(34.0, 0.0, 0.0));
        assert_eq!(series[1].w_axis.truncate(), glam::Vec3::new(34.0, 6.0, 0.0));

        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                r#"
Object MultipleDraws
  Draw = W3DModelDraw First
    DefaultConditionState
      Model = MISSILE_TEST
    End
  End
  Draw = W3DModelDraw Second
    DefaultConditionState
      Model = MissingLaterModel
    End
  End
End
"#,
                "MultipleDraws.ini",
            )
            .unwrap();
        let definition = parser.get_definition("MultipleDraws").unwrap();
        let mut template = crate::game_logic::ThingTemplate::new("MultipleDraws");
        template.set_authored_draw_models(None, &definition.draw_modules);
        let source = PristineBoneSource {
            drawings: template.receiving_draw_models_ref().unwrap(),
            condition_bits: 0,
            mesh_scale: 1.0,
        };
        let first = assets
            .pristine_bones_for_draws(&source, "muzzle", 1, 1)
            .expect("the first Draw satisfies the requested limit");
        assert_eq!(first.len(), 1);
        let error = assets
            .pristine_bones_for_draws(&source, "muzzle", 1, 3)
            .unwrap_err();
        assert!(error.contains("MissingLaterModel"), "{error}");
    }
}
