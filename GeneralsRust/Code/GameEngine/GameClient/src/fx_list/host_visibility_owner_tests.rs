//! FXList.cpp794-805: consume the primary's frozen owner observation once.
use super::*;
use generals_presentation::fx::HostFxObjectPose;
use std::sync::mpsc;

struct ObjectNugget(mpsc::Sender<HostFxObjectPose>);

impl FXNugget for ObjectNugget {
    fn do_fx_pos(
        &self,
        _: Option<&Coord3D>,
        _: Option<&Matrix3D>,
        _: f32,
        _: Option<&Coord3D>,
        _: f32,
    ) {
        panic!("real bridge must retain the object nugget route");
    }

    fn do_fx_obj_host(&self, primary: &HostFxObjectPose, _: Option<&HostFxObjectPose>) {
        self.0.send(*primary).unwrap();
    }
}

