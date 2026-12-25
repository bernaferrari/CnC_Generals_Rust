//! Real factory-installed draw callback and particle manager regressions.
//! Current animated render-object pose is verified separately.
use super::*;
use gamelogic::drawable::Drawable as _;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CHILD_MARKER: &str = "GENERALS_PARTICLE_DRAW_OWNER_FACTORY_CHILD";
const TEST_NAME: &str = "factory_admitted_microwave_draw_creates_real_attached_particle_rows";

/// This callback takes the child route before any one-shot managers/bridges are
/// installed. Exact-filter output is checked so a stale test path cannot pass.
fn run_as_bounded_test_child() -> bool {
    if std::env::var_os(CHILD_MARKER).is_some() {
        return true;
    }

    let crate_prefix = concat!(env!("CARGO_CRATE_NAME"), "::");
    let test_name = format!("{}::{TEST_NAME}", module_path!());
    let test_name = test_name
        .strip_prefix(crate_prefix)
        .expect("module path starts with this test crate");
    let mut child = Command::new(std::env::current_exe().expect("test executable"))
        .arg("--exact")
        .arg(test_name)
        .arg("--nocapture")
        .arg("--ignored")
        .env(CHILD_MARKER, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn bounded child test");
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let stdout_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).expect("read child stdout");
        bytes
    });
    let stderr_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).expect("read child stderr");
        bytes
    });

    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll child") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let stdout = String::from_utf8_lossy(&stdout_thread.join().unwrap()).into_owned();
            let stderr = String::from_utf8_lossy(&stderr_thread.join().unwrap()).into_owned();
            panic!("child timed out; stdout={stdout}; stderr={stderr}");
        }
        thread::sleep(Duration::from_millis(10));
    };
    let stdout = String::from_utf8_lossy(&stdout_thread.join().unwrap()).into_owned();
    let stderr = String::from_utf8_lossy(&stderr_thread.join().unwrap()).into_owned();
    assert!(
        status.success(),
        "child failed; stdout={stdout}; stderr={stderr}"
    );
    assert!(
        stdout.contains("1 passed; 0 failed"),
        "exact child test did not report one passing test; stdout={stdout}; stderr={stderr}"
    );
    false
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("GameClient manifest is nested under repository root")
        .to_path_buf()
}

type LogicDrawableHandle = std::sync::Arc<std::sync::RwLock<gamelogic::object::drawable::Drawable>>;

struct AdmittedDrawable {
    object_id: u32,
    drawable: LogicDrawableHandle,
}

fn admit_microwave(
    factory: &mut gamelogic::object::object_factory::ObjectFactory,
) -> AdmittedDrawable {
    let object_id = factory
        .create_object(
            "AmericaTankMicrowave",
            glam::Vec3::ZERO,
            None,
            generals_game_domain::primitives::ObjectCreationFlags::empty(),
        )
        .unwrap();
    let object = factory
        .get_object(object_id)
        .unwrap()
        .get_base_object()
        .unwrap();
    let drawable = object.read().unwrap().get_drawable().unwrap();
    AdmittedDrawable {
        object_id,
        drawable,
    }
}

fn system_ids() -> Vec<ParticleSystemId> {
    let guard = get_particle_system_manager().unwrap();
    guard.as_ref().unwrap().active_system_order.clone()
}

fn ordinary_draw(drawable: &LogicDrawableHandle) {
    drawable.write().unwrap().draw(
        None,
        &generals_presentation::draw::DrawTimeObservation::new(None, false, false, true),
    );
}

fn assert_created_rows(drawable: &LogicDrawableHandle, stopped: bool) -> Vec<ParticleSystemId> {
    let before = system_ids();
    ordinary_draw(drawable);
    let after = system_ids();
    assert_eq!(&after[..before.len()], before.as_slice());
    let created = after[before.len()..].to_vec();
    assert_eq!(
        created.len(),
        2,
        "ordinary draw creates exactly its two authored rows"
    );
    let drawable_id = drawable.read().unwrap().get_drawable_id();
    let guard = get_particle_system_manager().unwrap();
    let manager = guard.as_ref().unwrap();
    for (index, id) in created.iter().enumerate() {
        let system = manager.find_particle_system(*id).unwrap();
        assert_eq!(
            system.template().name(),
            ["MicrowaveLenzflare", "MicrowaveRotisserie"][index]
        );
        assert_eq!(
            system.attached_drawable_id(),
            crate::core::DrawableId(drawable_id)
        );
        assert_eq!(system.attached_object(), None);
        assert!(!system.is_saveable());
        assert_eq!(system.is_stopped(), stopped);
    }
    assert_eq!(
        manager.find_particle_system(created[1]).unwrap().position(),
        glam::Vec3::ZERO
    );
    created
}

fn assert_rows_stopped(ids: &[ParticleSystemId], stopped: bool) {
    let guard = get_particle_system_manager().unwrap();
    let manager = guard.as_ref().unwrap();
    for id in ids {
        assert_eq!(
            manager.find_particle_system(*id).unwrap().is_stopped(),
            stopped
        );
    }
}

fn set_model_shroud(drawable: &LogicDrawableHandle, shrouded: bool) {
    use gamelogic::object::draw::DrawModule;
    let entry = drawable
        .read()
        .unwrap()
        .modules()
        .into_iter()
        .find(|entry| entry.name().as_str() == "W3DTankDraw")
        .unwrap();
    entry.with_module(|module| {
        let tank = (module as &mut dyn std::any::Any)
            .downcast_mut::<gamelogic::object::draw::W3DTankDraw>()
            .unwrap();
        tank.set_fully_obscured_by_shroud(shrouded);
    });
}

