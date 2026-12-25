// Enhanced surfaces only. Lit colour can exceed one before the 8-bit target
// clips it, so a fire or explosion light bleaches orange paint to yellow and
// white. Bend the brightest channel onto a soft shoulder and keep most of the
// hue; a little per-channel clipping lets the hottest light still read as hot.
// Colours whose brightest channel stays at or below the knee pass unchanged.
const HIGHLIGHT_KNEE: f32 = 0.88;
fn highlight_rolloff(c: vec3f) -> vec3f {
    let peak = max(c.r, max(c.g, c.b));
    if peak <= HIGHLIGHT_KNEE { return c; }
    let span = 1.0 - HIGHLIGHT_KNEE;
    let shoulder = HIGHLIGHT_KNEE + span * (1.0 - exp(-(peak - HIGHLIGHT_KNEE) / span));
    return mix(c * (shoulder / peak), min(c, vec3f(shoulder)), 0.35);
}

// Combine point and spot lights before limiting them. Splitting one flash
// into several emitters should not make it brighter. This curve has unit
// slope at the knee and tends towards 1.65 without shifting the light's hue.
fn local_light_rolloff(incident: vec3f) -> vec3f {
    let peak = max(incident.r, max(incident.g, incident.b));
    let knee = 0.65;
    if peak <= knee { return incident; }
    let hot = peak - knee;
    return incident * ((knee + hot/(1.0+hot)) / peak);
}
