// Standing water reads the shared ground memory (group 2) for churn left by
// blasts, rotors and hulls. Modules without that group include
// water_churn_none.wgsl instead.
fn water_churn(ground: vec2<f32>) -> f32 {
    if (ground_memory_params.size.x <= 0.0) {
        return 0.0;
    }
    return ground_memory_at(ground).b;
}
