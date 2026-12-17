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
