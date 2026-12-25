#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;
use crate::material_system::ColorSourceType;

const VERTEX_DIFFUSE_BIT: u32 = 1 << 8;
const VERTEX_ILLUMINATION_BIT: u32 = 1 << 9;

impl StageMasks {
    pub(super) fn uses_only_first_uv(&self) -> bool {
        self.uv_channels == 0 && self.cube_mask & (VERTEX_DIFFUSE_BIT | VERTEX_ILLUMINATION_BIT) == 0
    }
}

pub(super) struct StageMasks {
    pub mask: u8,
    pub cube_mask: u32,
    pub hints: u32,
    pub alpha_mask: u32,
    pub uv_channels: u32,
}

// Retail W3D base textures use D for damage, E for heavy damage and R
// for rubble, optionally followed by snow/night variants. Never classify
// environment masks, decals in later stages, or arbitrary substring matches.
fn damage_bits(name: &str) -> u32 {
    const SNOW: u32 = 1 << 16;
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = file.rsplit_once('.').map_or(file, |(base, _)| base);
    if ["cvcarhulk", "pmrubble1", "pmrubble2", "rubble", "rubble snow"]
        .iter().any(|known| stem.eq_ignore_ascii_case(known))
    {
        return 3 << 11;
    }
    let Some((_, suffix)) = stem.rsplit_once('_') else { return 0 };
    if suffix.eq_ignore_ascii_case("dm2") { return 2 << 11; }
    if suffix.eq_ignore_ascii_case("dm3") { return 3 << 11; }
    let Some((&stage, variant)) = suffix.as_bytes().split_first() else { return 0 };
    if ![b"".as_slice(), b"s", b"n", b"sn", b"ns"].iter().any(|v| variant.eq_ignore_ascii_case(v)) {
        return 0;
    }
    let grade = match stage.to_ascii_lowercase() {
        b'd' => 1,
        b'e' => 2,
        b'r' => 3,
        _ => return 0,
    };
    let snow = variant.iter().any(|v| v.eq_ignore_ascii_case(&b's'));
    (grade << 11) | if snow { SNOW } else { 0 }
}

#[test]
fn damage_grade_recognizes_damage_and_seasonal_variants_only() {
    assert_eq!(damage_bits("ABPwrPlant_ES.dds"), (2 << 11) | (1 << 16));
    assert_eq!(damage_bits("CBTower_DNS.tga"), (1 << 11) | (1 << 16));
    assert_eq!(damage_bits("CBTower_DN.tga"), 1 << 11);
    for (name, grade) in [
        (r"Art\Textures\ABPwrPlant_ES.dds", 2), ("CBTower02_R.tga", 3),
        ("avhummer_d", 1), ("CVCarHulk.dds", 3), ("CBTemple_N.dds", 0),
        ("EXDirtDebris.tga", 0), ("floor_detail.dds", 0), ("base_red.dds", 0),
    ] {
        assert_eq!((damage_bits(name) >> 11) & 3, grade, "{name}");
    }
}

pub(super) fn compute_stage_masks(pass: &MaterialPassClass) -> StageMasks {
    let mut mask: u8 = 0;
    let mut cube_mask: u32 = 0;
    let mut hints: u32 = 0;
    let mut alpha_mask: u32 = 0;
    let mut uv_channels: u32 = 0;

    // Feature bits of the `texture_stage_mask.w` (cube_mask) uniform consumed
    // by every mesh shader variant (opaque/alpha/additive/skinned/decal):
    //   bits 0-7  stage N samples a cube map
    //   bit  8    the pass carries a diffuse vertex-color array (DCG / COLOR1)
    //   bit  9    the pass carries an illumination vertex-color array (DIG)
    //   bit 10    dynamic lighting enabled (VertexMaterialClass::UseLighting);
    //             prelit meshes (lighting OFF, COLOR1 on) skip the light loop
    //   bits 11-12  surface damage grade from the base texture
    //   bit 16     snow variant of the damaged base texture
    //   bit 17     continuous source-alpha blending without alpha test
    if pass.shader.blend_mode() == MaterialBlendMode::Alpha
        && pass.shader.get_alpha_test() == crate::rendering::shader_system::AlphaTestType::Disable
    {
        cube_mask |= 1 << 17;
    }
    const USE_LIGHTING_BIT: u32 = 1 << 10;

    if pass
        .diffuse_vertex_colors
        .as_ref()
        .is_some_and(|colors| !colors.is_empty())
    {
        cube_mask |= VERTEX_DIFFUSE_BIT;
    }
    if pass
        .illumination_vertex_colors
        .as_ref()
        .is_some_and(|colors| !colors.is_empty())
    {
        cube_mask |= VERTEX_ILLUMINATION_BIT;
    }
    // Passes without a vertex material keep the legacy lit behaviour.
    let use_lighting = pass
        .vertex_material
        .as_ref()
        .map(|material| material.use_lighting)
        .unwrap_or(true);
    if use_lighting {
        cube_mask |= USE_LIGHTING_BIT;
    }

    for stage in 0..MAX_TEXTURE_STAGES {
        if let Some(texture) = pass.get_texture(stage) {
            if stage == 0 && use_lighting {
                cube_mask |= damage_bits(texture.get_name());
            }
            mask |= 1 << stage;
            let hint_bits = texture.stage_settings.hint.to_bits() & 0x0F;
            hints |= hint_bits << (stage * 4);
            if texture.stage_settings.alpha_is_bitmap {
                alpha_mask |= 1 << stage;
            }
            let channel_bits = (pass.stage_uv_channel(stage) as u32) & 0x3;
            uv_channels |= channel_bits << (stage * 2);
        }
    }

    StageMasks {
        mask,
        cube_mask,
        hints,
        alpha_mask,
        uv_channels,
    }
}

pub(super) fn sampler_descriptor_for_settings(
    settings: &TextureStageSettings,
    config: crate::config::RendererConfig,
) -> SamplerDescriptor<'static> {
    let (mag_filter, min_filter, mipmap_filter) = match settings.filter {
        TextureFilterMode::Point | TextureFilterMode::Nearest => (
            FilterMode::Nearest,
            FilterMode::Nearest,
            wgpu::MipmapFilterMode::Nearest,
        ),
        TextureFilterMode::Linear => (
            FilterMode::Linear,
            FilterMode::Linear,
            wgpu::MipmapFilterMode::Linear,
        ),
        TextureFilterMode::Anisotropic => (
            FilterMode::Linear,
            FilterMode::Linear,
            wgpu::MipmapFilterMode::Linear,
        ),
    };

    // Archive-backed color maps arrive with the default stage rather than
    // a W3D descriptor. Filter them like the authored base stage. Leave
    // sprite masks, point sampling and environment maps alone.
    let anisotropy_clamp = match settings.filter {
        TextureFilterMode::Anisotropic => settings.anisotropy,
        TextureFilterMode::Linear
            if *settings == TextureStageSettings::default()
                && config.filter_quality == crate::config::TextureFilterQuality::Anisotropic =>
        {
            config.max_anisotropy
        }
        _ => 1,
    }.clamp(1, 16);

    SamplerDescriptor {
        label: Some("MeshManager Stage Sampler"),
        address_mode_u: convert_address_mode(settings.address_u),
        address_mode_v: convert_address_mode(settings.address_v),
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter,
        min_filter,
        mipmap_filter,
        anisotropy_clamp,
        ..Default::default()
    }
}

pub(super) fn convert_address_mode(mode: TextureAddressMode) -> AddressMode {
    match mode {
        TextureAddressMode::Wrap => AddressMode::Repeat,
        TextureAddressMode::Repeat => AddressMode::Repeat,
        TextureAddressMode::Clamp => AddressMode::ClampToEdge,
        TextureAddressMode::Mirror => AddressMode::MirrorRepeat,
        TextureAddressMode::Border => AddressMode::ClampToBorder,
    }
}

/// Preserve C++ vertmaterial.cpp:299-307: material opacity is diffuse alpha.
pub(super) fn material_properties(
    material: Option<&VertexMaterialClass>,
) -> ([f32; 4], [f32; 4], [f32; 4]) {
    if let Some(mat) = material {
        (
            [mat.diffuse.x, mat.diffuse.y, mat.diffuse.z, mat.opacity],
            [
                mat.specular.x,
                mat.specular.y,
                mat.specular.z,
                mat.shininess,
            ],
            [mat.emissive.x, mat.emissive.y, mat.emissive.z, 1.0],
        )
    } else {
        (
            [0.8, 0.8, 0.8, 1.0],
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        )
    }
}

#[cfg(test)]
mod compute_stage_masks_tests {
    use super::*;

    const VERTEX_DIFFUSE_BIT: u32 = 1 << 8;
    const VERTEX_ILLUMINATION_BIT: u32 = 1 << 9;
    const USE_LIGHTING_BIT: u32 = 1 << 10;

    #[test]
    fn material_uniform_preserves_authored_diffuse_opacity() {
        let mut material = VertexMaterialClass::new("authored-alpha");
        material.diffuse = Vec3::new(0.25, 0.5, 0.75);
        for opacity in [0.0, 0.5, 1.0] {
            material.opacity = opacity;
            let (diffuse, _, _) = material_properties(Some(&material));
            assert_eq!(diffuse, [0.25, 0.5, 0.75, opacity]);
        }
        assert_eq!(material_properties(None).0[3], 1.0);
    }

    #[test]
    fn pass_without_material_or_colors_keeps_lighting_and_disables_vertex_colors() {
        let pass = MaterialPassClass::new();
        let masks = compute_stage_masks(&pass);

        // No vertex material bound: legacy lit behaviour.
        assert_eq!(masks.cube_mask & USE_LIGHTING_BIT, USE_LIGHTING_BIT);
        assert_eq!(masks.cube_mask & VERTEX_DIFFUSE_BIT, 0);
        assert_eq!(masks.cube_mask & VERTEX_ILLUMINATION_BIT, 0);
    }

    #[test]
    fn compact_skin_requires_uv_zero_and_no_vertex_colors() {
        let mut masks = compute_stage_masks(&MaterialPassClass::new());
        assert!(masks.uses_only_first_uv());
        masks.uv_channels = 1 << 14;
        assert!(!masks.uses_only_first_uv());
        masks.uv_channels = 0;
        for bit in [VERTEX_DIFFUSE_BIT, VERTEX_ILLUMINATION_BIT] {
            masks.cube_mask = bit;
            assert!(!masks.uses_only_first_uv());
        }
    }

    #[test]
    fn vertex_color_arrays_set_bits_8_and_9() {
        let mut pass = MaterialPassClass::new();
        assert_eq!(compute_stage_masks(&pass).cube_mask & VERTEX_DIFFUSE_BIT, 0);

        pass.diffuse_vertex_colors = Some(vec![Vec4::new(0.5, 0.5, 0.5, 1.0)]);
        pass.illumination_vertex_colors = Some(vec![Vec4::new(1.0, 1.0, 1.0, 1.0)]);
        let masks = compute_stage_masks(&pass);

        assert_eq!(masks.cube_mask & VERTEX_DIFFUSE_BIT, VERTEX_DIFFUSE_BIT);
        assert_eq!(
            masks.cube_mask & VERTEX_ILLUMINATION_BIT,
            VERTEX_ILLUMINATION_BIT
        );
    }

    #[test]
    fn prelit_material_clears_lighting_bit_and_lit_material_sets_it() {
        let mut prelit = MaterialPassClass::new();
        let mut material = VertexMaterialClass::new("prelit");
        material.use_lighting = false;
        prelit.vertex_material = Some(Arc::new(material));
        assert_eq!(
            compute_stage_masks(&prelit).cube_mask & USE_LIGHTING_BIT,
            0,
            "prelit meshes (lighting OFF, COLOR1 on) must skip the light loop"
        );

        let mut lit = MaterialPassClass::new();
        let mut material = VertexMaterialClass::new("lit");
        material.use_lighting = true;
        lit.vertex_material = Some(Arc::new(material));
        assert_eq!(
            compute_stage_masks(&lit).cube_mask & USE_LIGHTING_BIT,
            USE_LIGHTING_BIT
        );
    }

}

#[test]
fn mesh_zoom_filter_respects_base_quality_and_point_sampled_stages() {
    use crate::config::{RendererConfig, TextureFilterQuality};
    let mut config = RendererConfig::default();
    config.max_anisotropy = 8;
    let mut stage = TextureStageSettings::default();
    let sampler = sampler_descriptor_for_settings(&stage, config);
    assert_eq!(sampler.anisotropy_clamp, 8);
    assert_eq!(sampler.mipmap_filter, wgpu::MipmapFilterMode::Linear);
    config.filter_quality = TextureFilterQuality::Trilinear;
    assert_eq!(sampler_descriptor_for_settings(&stage, config).anisotropy_clamp, 1);
    stage.filter = TextureFilterMode::Anisotropic;
    stage.anisotropy = 4;
    assert_eq!(sampler_descriptor_for_settings(&stage, config).anisotropy_clamp, 4);
    stage.filter = TextureFilterMode::Point;
    assert_eq!(sampler_descriptor_for_settings(&stage, config).anisotropy_clamp, 1);
}
