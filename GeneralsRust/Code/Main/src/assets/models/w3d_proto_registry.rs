//! Extra C++ `PrototypeClass` kinds the live Main registry must retain.
//!
//! `WW3DAssetManager` registers Collection / Box / Ring / Sphere / Aggregate /
//! Null / DistLOD / Dazzle / ParticleEmitter in addition to Mesh/HLod/HModel.

use super::W3DModel;

/// Extra prototype kinds stored on [`W3DModel`] after the live loader parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum W3dExtraPrototypeKind {
    Emitter { emitter_index: usize },
    Dazzle { dazzle_index: usize },
    Box { box_index: usize },
    Ring { ring_index: usize },
    Sphere { sphere_index: usize },
    Null { null_index: usize },
    Collection { collection_index: usize },
    Aggregate { aggregate_index: usize },
    DistLod { dist_lod_index: usize },
}

pub fn extra_prototypes(model: &W3DModel) -> Vec<(String, W3dExtraPrototypeKind)> {
    let mut out = Vec::new();
    push_named(
        &mut out,
        model.emitters.iter().map(|p| p.name.as_str()),
        |i| W3dExtraPrototypeKind::Emitter { emitter_index: i },
    );
    push_named(
        &mut out,
        model.dazzles.iter().map(|p| p.name.as_str()),
        |i| W3dExtraPrototypeKind::Dazzle { dazzle_index: i },
    );
    push_named(&mut out, model.boxes.iter().map(|p| p.name.as_str()), |i| {
        W3dExtraPrototypeKind::Box { box_index: i }
    });
    push_named(&mut out, model.rings.iter().map(|p| p.name.as_str()), |i| {
        W3dExtraPrototypeKind::Ring { ring_index: i }
    });
    push_named(
        &mut out,
        model.spheres.iter().map(|p| p.name.as_str()),
        |i| W3dExtraPrototypeKind::Sphere { sphere_index: i },
    );
    push_named(&mut out, model.nulls.iter().map(|p| p.name.as_str()), |i| {
        W3dExtraPrototypeKind::Null { null_index: i }
    });
    push_named(
        &mut out,
        model.collections.iter().map(|p| p.name.as_str()),
        |i| W3dExtraPrototypeKind::Collection {
            collection_index: i,
        },
    );
    push_named(
        &mut out,
        model.aggregates.iter().map(|p| p.name.as_str()),
        |i| W3dExtraPrototypeKind::Aggregate { aggregate_index: i },
    );
    push_named(
        &mut out,
        model.dist_lods.iter().map(|p| p.name.as_str()),
        |i| W3dExtraPrototypeKind::DistLod { dist_lod_index: i },
    );
    out
}

fn push_named<'a, I, F>(out: &mut Vec<(String, W3dExtraPrototypeKind)>, names: I, kind: F)
where
    I: IntoIterator<Item = &'a str>,
    F: Fn(usize) -> W3dExtraPrototypeKind,
{
    for (index, name) in names.into_iter().enumerate() {
        if name.is_empty() {
            continue;
        }
        out.push((name.to_string(), kind(index)));
    }
}
