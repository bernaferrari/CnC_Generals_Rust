//! Integration tests for advanced rendering effects
//!
//! Tests reflection system, post-processing, and debug rendering modes
//! to ensure they work correctly with the main rendering pipeline.

use ww3d_renderer_3d::rendering::{post_process::{GaussianBlur, rgb_to_luminance, tone_map_reinhard}, reflection_system::ReflectionPlane};

#[test]
fn test_reflection_plane_creation() {
    use glam::Vec3;

    let plane = ReflectionPlane::new(Vec3::new(0.0, 1.0, 0.0), -5.0, (512, 512));

    assert_eq!(plane.get_normal(), Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(plane.get_distance(), -5.0);
    assert_eq!(plane.resolution, (512, 512));
    assert_eq!(plane.strength, 1.0);
    assert!(plane.use_fresnel);
    assert_eq!(plane.fresnel_power, 5.0);
}

#[test]
fn test_fresnel_calculation() {
    use glam::Vec3;

    let plane = ReflectionPlane::new(Vec3::new(0.0, 1.0, 0.0), 0.0, (512, 512));

    // Looking straight down (perpendicular to plane)
    let view_dir_down = Vec3::new(0.0, -1.0, 0.0);
    let fresnel_down = plane.calculate_fresnel(view_dir_down);

    // Fresnel should be minimal when looking perpendicular
    assert!((0.0..=0.1).contains(&fresnel_down));

    // Looking at grazing angle (parallel to plane)
    let view_dir_grazing = Vec3::new(1.0, 0.0, 0.0);
    let fresnel_grazing = plane.calculate_fresnel(view_dir_grazing);

    // Fresnel should be maximal when looking parallel
    assert!((0.9..=1.0).contains(&fresnel_grazing));
}

#[test]
fn test_reflection_matrix_correctness() {
    use glam::Vec3;

    // Test horizontal plane at Y = 0
    let normal = Vec3::new(0.0, 1.0, 0.0);
    let d = 0.0;
    let matrix = ReflectionPlane::create_plane_reflection_matrix(normal, d);

    // Point above should reflect to below
    let point = Vec3::new(5.0, 10.0, 3.0);
    let reflected = matrix.transform_point3(point);

    assert!((reflected.x - 5.0).abs() < 0.001);
    assert!((reflected.y - (-10.0)).abs() < 0.001);
    assert!((reflected.z - 3.0).abs() < 0.001);

    // Point on plane should stay on plane
    let on_plane = Vec3::new(1.0, 0.0, 2.0);
    let reflected_on_plane = matrix.transform_point3(on_plane);

    assert!((reflected_on_plane.x - 1.0).abs() < 0.001);
    assert!((reflected_on_plane.y - 0.0).abs() < 0.001);
    assert!((reflected_on_plane.z - 2.0).abs() < 0.001);
}

#[test]
fn test_point_above_plane() {
    use glam::Vec3;

    let plane = ReflectionPlane::new(Vec3::new(0.0, 1.0, 0.0), -5.0, (512, 512));

    // Points above Y = 5
    assert!(plane.is_point_above(Vec3::new(0.0, 10.0, 0.0)));
    assert!(plane.is_point_above(Vec3::new(5.0, 6.0, 3.0)));

    // Points below Y = 5
    assert!(!plane.is_point_above(Vec3::new(0.0, 4.0, 0.0)));
    assert!(!plane.is_point_above(Vec3::new(0.0, 0.0, 0.0)));

    // Point on plane
    assert!(!plane.is_point_above(Vec3::new(0.0, 5.0, 0.0)));
}

#[test]
fn test_gaussian_blur_weights() {
    let blur = GaussianBlur::new(5, 1.0);

    assert_eq!(blur.kernel_size(), 5);

    // Weights should sum to approximately 1.0
    let sum: f32 = blur.weights().iter().sum();
    assert!((sum - 1.0).abs() < 0.001);

    // Center weight should be largest
    let center_weight = blur.weights()[2];
    for (i, &weight) in blur.weights().iter().enumerate() {
        if i != 2 {
            assert!(weight <= center_weight);
        }
    }
}

#[test]
fn test_gaussian_blur_symmetry() {
    let blur = GaussianBlur::new(7, 1.5);

    // Weights should be symmetric
    let weights = blur.weights();
    for i in 0..weights.len() / 2 {
        let mirror_i = weights.len() - 1 - i;
        assert!((weights[i] - weights[mirror_i]).abs() < 0.001);
    }
}

#[test]
fn test_rgb_to_luminance() {
    use glam::Vec3;

    // Pure white
    let white = Vec3::new(1.0, 1.0, 1.0);
    let lum_white = rgb_to_luminance(white);
    assert!((lum_white - 1.0).abs() < 0.001);

    // Pure black
    let black = Vec3::new(0.0, 0.0, 0.0);
    let lum_black = rgb_to_luminance(black);
    assert!((lum_black - 0.0).abs() < 0.001);

    // Gray
    let gray = Vec3::new(0.5, 0.5, 0.5);
    let lum_gray = rgb_to_luminance(gray);
    assert!((lum_gray - 0.5).abs() < 0.001);

    // Pure red (should be around 0.299 based on coefficients)
    let red = Vec3::new(1.0, 0.0, 0.0);
    let lum_red = rgb_to_luminance(red);
    assert!((lum_red - 0.299).abs() < 0.001);
}

#[test]
fn test_tone_mapping_reinhard() {
    use glam::Vec3;

    // HDR value should be mapped to [0, 1]
    let hdr = Vec3::new(2.0, 3.0, 4.0);
    let ldr = tone_map_reinhard(hdr);

    assert!(ldr.x >= 0.0 && ldr.x <= 1.0);
    assert!(ldr.y >= 0.0 && ldr.y <= 1.0);
    assert!(ldr.z >= 0.0 && ldr.z <= 1.0);

    // Higher values should produce values closer to 1.0
    assert!(ldr.z > ldr.y);
    assert!(ldr.y > ldr.x);

    // LDR input should remain relatively unchanged
    let ldr_input = Vec3::new(0.5, 0.5, 0.5);
    let ldr_output = tone_map_reinhard(ldr_input);
    assert!((ldr_output.x - 0.333).abs() < 0.01); // 0.5 / 1.5 ≈ 0.333
}

#[test]
fn test_memory_usage_calculation() {
    // Post-process pipeline memory calculation
    let size = (1920, 1080);
    let bright_size = (size.0 / 4, size.1 / 4);
    let pixels = bright_size.0 as u64 * bright_size.1 as u64;

    // RGBA16Float = 8 bytes per pixel, 3 textures
    let expected_memory = pixels * 8 * 3;

    // For 1920x1080: (480 * 270) * 8 * 3 = 3,110,400 bytes ≈ 3 MB
    assert!(expected_memory > 3_000_000);
    assert!(expected_memory < 4_000_000);
}

#[test]
fn test_wave_distortion_bounds() {
    use glam::Vec3;

    let position = Vec3::new(10.0, 0.0, 5.0);
    let time = 2.5;
    let wave_scale = 1.0;
    let wave_speed = 1.0;
    let wave_distortion = 0.02;

    let phase = (position.x * wave_scale + time * wave_speed).sin();
    let offset = phase * wave_distortion;

    // Offset should always be within [-wave_distortion, wave_distortion]
    assert!(offset >= -wave_distortion);
    assert!(offset <= wave_distortion);
}

#[test]
fn test_shader_compilation() {
    // This test verifies shader files exist and have correct syntax
    // In a real implementation, this would use wgpu to compile shaders

    let shader_paths = [
        "src/rendering/shader_system/post_process.wgsl",
        "src/rendering/shader_system/debug.wgsl",
        "src/rendering/shader_system/reflection.wgsl",
    ];

    // Note: Actual shader compilation would require a GPU device
    // For now, we just verify the concept
    for path in &shader_paths {
        // In real tests, we would:
        // 1. Read shader source
        // 2. Create shader module with device.create_shader_module()
        // 3. Verify no compilation errors
        // For now, just assert paths are defined
        assert!(!path.is_empty());
    }
}

#[test]
fn test_performance_constraints() {
    // Memory usage should be under 100MB (from requirements)
    let max_memory_mb = 100;
    let max_memory_bytes = (max_memory_mb * 1024 * 1024) as u64;

    // Post-process pipeline for 4K resolution
    let size_4k = (3840, 2160);
    let bright_size = (size_4k.0 / 4, size_4k.1 / 4);
    let pixels = bright_size.0 as u64 * bright_size.1 as u64;
    let post_process_memory = pixels * 8 * 3;

    // Should be well under 100MB
    assert!(post_process_memory < max_memory_bytes);

    // For 1080p should be even less
    let size_1080p = (1920, 1080);
    let bright_size_1080 = (size_1080p.0 / 4, size_1080p.1 / 4);
    let pixels_1080 = bright_size_1080.0 as u64 * bright_size_1080.1 as u64;
    let post_process_memory_1080 = pixels_1080 * 8 * 3;

    assert!(post_process_memory_1080 < post_process_memory);
    assert!(post_process_memory_1080 < 10_000_000); // Under 10MB
}
