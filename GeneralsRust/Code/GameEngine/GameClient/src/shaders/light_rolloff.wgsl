// Enhanced receivers of fire and explosion light. Same shoulder as the vehicle
// highlight_rolloff in ww3d-renderer-3d: bend the brightest channel onto a
// soft knee and keep most of the hue, so a flash warms orange ground and
// smoke instead of bleaching it to white. The knee starts no lower than the
// receiver's unlit colour, which is therefore returned exactly when no light
// arrives; bright authored ground and pale smoke never dim.
const LIGHT_ROLLOFF_KNEE: f32 = 0.88;
fn light_rolloff(unlit: vec3f, lit: vec3f) -> vec3f {
    let knee = max(LIGHT_ROLLOFF_KNEE, max(unlit.r, max(unlit.g, unlit.b)));
    let peak = max(lit.r, max(lit.g, lit.b));
    if peak <= knee { return lit; }
    let span = max(1.0 - knee, 1e-4);
    let shoulder = knee + span * (1.0 - exp(-(peak - knee) / span));
    return mix(lit * (shoulder / peak), min(lit, vec3f(shoulder)), 0.35);
}
