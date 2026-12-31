//! W3DAssetManager.cpp Recolor_Mesh uses case-insensitive ASCII prefixes.
//! Both renderers may receive qualified names from the asset loader.

/// W3DAssetManager.cpp:885 uses strchr to skip one model qualifier.
pub fn mesh_uses_house_color_vertex_material(mesh_name: &str) -> bool {
    let leaf = mesh_name
        .split_once('.')
        .map_or(mesh_name, |(_, name)| name)
        .trim();
    leaf.get(..10)
        .is_some_and(|name| name.eq_ignore_ascii_case("HOUSECOLOR"))
}

/// C++ Recolor_Mesh texture test: name starts with `ZHC`.
pub fn texture_uses_house_color_remap(texture_name: &str) -> bool {
    let file = texture_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(texture_name)
        .trim();
    file.get(..3)
        .is_some_and(|name| name.eq_ignore_ascii_case("ZHC"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recolor_only_matches_prefixes_on_the_asset_leaf() {
        assert!(mesh_uses_house_color_vertex_material("HOUSECOLOR"));
        assert!(mesh_uses_house_color_vertex_material("Tank.HouseColor01"));
        assert!(!mesh_uses_house_color_vertex_material("HouseColor.Turret"));
        assert!(texture_uses_house_color_remap("zhc01.tga"));
        assert!(texture_uses_house_color_remap(r"Art\Textures\ZHCBody.dds"));
        assert!(!texture_uses_house_color_remap("ZHC/Body.dds"));
    }

    #[test]
    fn mesh_qualification_stops_at_the_first_dot_like_strchr() {
        assert!(mesh_uses_house_color_vertex_material("Tank.HOUSECOLOR.01"));
        assert!(!mesh_uses_house_color_vertex_material(
            "Tank.Body.HOUSECOLOR"
        ));
    }

    #[test]
    fn malformed_or_non_ascii_prefixes_are_not_house_colors() {
        assert!(!mesh_uses_house_color_vertex_material("Tank.HOUSECOLOé"));
        assert!(!texture_uses_house_color_remap("ZHé.dds"));
        assert!(!mesh_uses_house_color_vertex_material("Tank."));
        assert!(!texture_uses_house_color_remap("ZH"));
    }
}
