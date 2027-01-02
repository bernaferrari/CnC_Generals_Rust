//! Explicit native material admission, Draw clocks, lifetime and archive continuation.
use super::*;
use crate::drawable::drawable::{DrawableIconTemplates, StealthLook, TintStatus};
use crate::effects::particle_manager::{ParticleSystemManager, get_particle_system_manager_mut};

fn client(epoch: u64) -> (GameClient, NativeMaterialObservation) {
    let mut receiver = GameClient::new().unwrap();
    receiver
        .sync_presentation_drawables([super::tests::presentation_drawable_sync_for_test(
            42,
            epoch,
            "MaterialReceiver",
            true,
            false,
            [0.; 3],
            0.,
        )])
        .unwrap();
    let key = receiver
        .presentation_direct_drawable_state(epoch, 42)
        .unwrap()
        .binding_key;
    (
        receiver,
        NativeMaterialObservation {
            binding_key: key,
            effectively_dead: false,
            frenzy: false,
            look: StealthLook::None,
            is_disguised: false,
            is_mine: false,
            friendly_opacity: 0.5,
            pending_opacity: Some(1.0),
        },
    )
}
fn basic(client: &mut GameClient, fact: NativeMaterialObservation) -> &mut BasicDrawable {
    client
        .find_drawable_by_id_mut(fact.binding_key.drawable_id)
        .unwrap()
        .as_any_mut()
        .downcast_mut()
        .unwrap()
}
fn opacity(client: &GameClient) -> f32 {
    client.capture_presentation_material_opacities()[0].1
}

#[test]
fn native_emp_write_preserves_signed_color_on_exact_receiving_drawable() {
    crate::test_support::ensure_ambient_host();
    let (mut receiver, fact) = client(71);
    let (mut peer, peer_fact) = client(72);
    let key = fact.binding_key;
    let peer_key = peer_fact.binding_key;
    assert_eq!(key.object_id, peer_key.object_id);
    assert_eq!(key.drawable_id, peer_key.drawable_id);

    let observe = |client: &mut GameClient, key| {
        client
            .borrow_native_drawable_owner()
            .observe_emp_visual(key)
            .unwrap()
    };
    let update_without_display = |client: &mut GameClient, frame| {
        client.set_frame(frame);
        client
            .update_drawables_local(
                0.,
                NativeParticleFrames {
                    logic_frame: frame,
                    client_frame: frame,
                },
            )
            .unwrap();
    };

    let preflash = [-1., 1., 1.];
    let end = [
        -2.5,
        5.0 * (128.0 / 255.0) - 2.5,
        5.0 * (128.0 / 255.0) - 2.5,
    ];
    let flash = NativeDrawableColorWrite::Flash {
        color: end,
        decay_frames: 9999,
        attack_frames: 12,
        sustain_frames: 1,
    };
    assert!(
        receiver
            .borrow_native_drawable_owner()
            .write_emp_visual(peer_key, 9.0, Some(flash))
            .is_err()
    );
    assert!(
        peer.borrow_native_drawable_owner()
            .observe_emp_visual(key)
            .is_err()
    );
    assert_eq!(observe(&mut receiver, key), (1., [0.; 3]));

    receiver
        .borrow_native_drawable_owner()
        .write_emp_visual(key, 0.11, Some(NativeDrawableColorWrite::Tint(preflash)))
        .unwrap();
    assert_eq!(observe(&mut receiver, key), (0.11, [0.; 3]));
    update_without_display(&mut receiver, 102);
    assert_eq!(observe(&mut receiver, key), (0.11, preflash));

    receiver
        .borrow_native_drawable_owner()
        .write_emp_visual(key, 0.21, Some(flash))
        .unwrap();
    assert_eq!(observe(&mut receiver, key), (0.21, preflash));
    update_without_display(&mut receiver, 103);
    let first = std::array::from_fn(|i| preflash[i] + (end[i] - preflash[i]) * (1.0 / 12.0));
    assert_eq!(observe(&mut receiver, key), (0.21, first));
    assert_eq!(observe(&mut receiver, key), (0.21, first));

    receiver
        .borrow_native_drawable_owner()
        .write_emp_visual(key, 0.31, None)
        .unwrap();
    update_without_display(&mut receiver, 104);
    let second = std::array::from_fn(|i| first[i] + (end[i] - preflash[i]) * (1.0 / 12.0));
    assert_eq!(observe(&mut receiver, key), (0.31, second));
    assert_eq!(
        basic(&mut receiver, fact).get_instance_transform(),
        Matrix4::identity()
    );
    assert_eq!(observe(&mut peer, peer_key), (1., [0.; 3]));

    receiver
        .sync_presentation_drawables([super::tests::presentation_drawable_sync_for_test(
            42,
            71,
            "RecreatedEmpVisual",
            true,
            false,
            [0.; 3],
            0.,
        )])
        .unwrap();
    let replacement = receiver
        .presentation_direct_drawable_state(71, 42)
        .unwrap()
        .binding_key;
    assert_ne!(key, replacement);
    let mut owner = receiver.borrow_native_drawable_owner();
    assert!(owner.write_emp_visual(key, 9.0, Some(flash)).is_err());
    assert!(owner.observe_emp_visual(key).is_err());
    assert_eq!(
        owner.observe_emp_visual(replacement).unwrap(),
        (1., [0.; 3])
    );
}

#[test]
fn receiving_material_draw_is_explicit_previsibility_and_instance_isolated() {
    crate::test_support::ensure_ambient_host();
    let (mut receiver, mut fact) = client(11);
    let (mut peer, peer_fact) = client(12);
    assert_eq!(
        fact.binding_key.drawable_id,
        peer_fact.binding_key.drawable_id
    );
    receiver.prepare_presentation_materials(&[fact]).unwrap();
    peer.prepare_presentation_materials(&[peer_fact]).unwrap();
    basic(&mut receiver, fact).set_visible(false);
    basic(&mut receiver, fact).update_after_client_modules(1);
    assert_eq!(opacity(&receiver), 1.0);
    assert!(receiver.advance_native_material_draw(&[peer_fact]).is_err());
    assert!(receiver.advance_native_material_draw(&[]).is_err());
    assert_eq!(
        opacity(&receiver),
        1.0,
        "invalid batches leave owner untouched"
    );
    receiver.advance_native_material_draw(&[fact]).unwrap();
    assert_eq!(opacity(&receiver), 0.8, "hidden native Draw still fades");
    assert_eq!(
        opacity(&peer),
        1.0,
        "equal IDs do not discover a peer world"
    );
    // A Draw never replays an already accepted absolute command.
    receiver.advance_native_material_draw(&[fact]).unwrap();
    assert_eq!(opacity(&receiver), 0.8 * 0.8);
    fact.effectively_dead = true;
    fact.frenzy = true;
    receiver.advance_native_material_draw(&[fact]).unwrap();
    assert_eq!(
        opacity(&receiver),
        0.8 * 0.8,
        "FRENZY precedes effective death"
    );
    fact.frenzy = false;
    receiver.advance_native_material_draw(&[fact]).unwrap();
    assert_eq!(opacity(&receiver), 0.0);
}

#[test]
fn objectless_material_draw_keeps_core_frenzy_and_threshold_rules() {
    crate::test_support::ensure_ambient_host();
    let mut drawable = BasicDrawable::new(DrawableId(7));
    drawable.set_second_material_pass_opacity(1.0);
    drawable.set_tint_status(TintStatus::FRENZY);
    drawable.advance_core_material_draw();
    assert_eq!(drawable.material_pass_opacity(), 1.0);
    drawable.clear_tint_status(TintStatus::FRENZY);
    drawable.advance_core_material_draw();
    assert_eq!(drawable.material_pass_opacity(), 0.8);
}
