use glam::{Quat, Vec3};
use ww3d_animation::HTreeClass;

mod fixture {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../ww3d-animation/tests/support/compressed_fixture.rs"));
}

fn hierarchy() -> HTreeClass {
    let mut tree = HTreeClass::with_name("TEST");
    tree.init_default();
    tree.add_pivot("BONE", 0, Vec3::ZERO, Quat::IDENTITY);
    tree
}

