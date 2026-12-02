#[cfg(test)]
mod scene_point_light_fade_tests {
    use super::{ScenePointLight, ScenePointLightState};

    fn state() -> ScenePointLightState {
        ScenePointLightState {
            light: ScenePointLight {
                id: 7,
                pos: [1.0, 2.0, 3.0],
                ambient: [0.5, 0.25, 0.0],
                diffuse: [1.0, 0.5, 0.25],
                far_start: 3.0,
                far_end: 20.0,
                enabled: true,
                fade_remaining: 0,
            },
            fade: None,
        }
    }

    #[test]
    fn five_frame_fade_scales_from_original_targets_like_cpp() {
        let mut state = state();
        state.begin_fade(5);

        for (remaining, factor) in [(4, 0.8), (3, 0.6), (2, 0.4), (1, 0.2)] {
            assert!(!state.advance_fade());
            assert_eq!(state.light.fade_remaining, remaining);
            assert_eq!(state.light.ambient, [0.5 * factor, 0.25 * factor, 0.0]);
            assert_eq!(
                state.light.diffuse,
                [1.0 * factor, 0.5 * factor, 0.25 * factor]
            );
            assert_eq!(state.light.far_end, (20.0 * factor).max(3.0));
            assert!(state.light.enabled);
        }

        assert!(state.advance_fade());
        assert_eq!(state.light.fade_remaining, 0);
        assert!(!state.light.enabled);
        assert!(state.fade.is_none());
    }

    #[test]
    fn zero_frame_fade_keeps_light_enabled_like_cpp_nondecaying_light() {
        let mut state = state();
        let original = state.light.clone();

        state.begin_fade(0);

        assert!(state.fade.is_none());
        assert_eq!(state.light.fade_remaining, 0);
        for _ in 0..3 {
            assert!(!state.advance_fade());
            assert_eq!(state.light.pos, original.pos);
            assert_eq!(state.light.ambient, original.ambient);
            assert_eq!(state.light.diffuse, original.diffuse);
            assert_eq!(state.light.far_end, original.far_end);
            assert!(state.light.enabled);
        }
    }

    #[test]
    fn update_cancels_fade_and_restores_full_light_under_same_record() {
        let mut state = state();
        state.begin_fade(5);
        assert!(!state.advance_fade());

        state.update([4.0, 5.0, 6.0], [0.2; 3], [0.4; 3], 2.0, 12.0);

        assert!(state.fade.is_none());
        assert_eq!(state.light.fade_remaining, 0);
        assert_eq!(state.light.pos, [4.0, 5.0, 6.0]);
        assert_eq!(state.light.ambient, [0.2; 3]);
        assert_eq!(state.light.diffuse, [0.4; 3]);
        assert_eq!(state.light.far_end, 12.0);
        assert!(state.light.enabled);
    }
}
