import { projectedShroud } from '../fow/ProjectedShroud.ts';

export const impactVertex = /* glsl */ `
  varying vec2 vGround;
  void main() {
    vec4 wp = modelMatrix * vec4(position, 1.);
    vGround = wp.xz;
    gl_Position = projectionMatrix * viewMatrix * wp;
  }
`;

export const impactFragment = /* glsl */ `
  ${projectedShroud}
  varying vec2 vGround;
  uniform vec2 uOrigin;
  uniform vec3 uTint;
  uniform float uRadius;
  uniform float uSeed;
  uniform float uAge;
  uniform float uTime;
  uniform float uStrength;
  uniform float uFront;
  uniform float uPressure;
  uniform bool uNuclear;
  uniform bool uWater;
  uniform bool uField;
  uniform bool uLive;
  uniform vec2 uDrift;
  uniform sampler2D uGrid;
  uniform vec2 uGridCenter;
  uniform float uDose;
  uniform bool uFallout;

  float scatter(vec2 p) {
    vec3 w = fract(vec3(p.xyx) * vec3(.1031, .1030, .0973));
    w += dot(w, w.yzx + 33.33);
    return fract((w.x + w.y) * w.z);
  }

  float noiseAt(vec2 p) {
    vec2 i = floor(p);
    vec2 f = smoothstep(vec2(0.), vec2(1.), fract(p));
    return mix(mix(scatter(i), scatter(i + vec2(1., 0.)), f.x),
               mix(scatter(i + vec2(0., 1.)), scatter(i + 1.), f.x), f.y);
  }

  float band(float x, float width) {
    return 1. - smoothstep(0., width + fwidth(x), abs(x));
  }

  // GameClient/shaders/contamination.wgsl. Both the coarse reading and
  // its gradient come from the same nine cells, so the hot edge stays at
  // the hazardous dose as a field builds or dissipates.
  float grainAt(vec2 p) { return noiseAt(p) - .5; }
  vec2 taintHash(vec2 p) {
    vec3 q = fract(vec3(p.xyx) * vec3(.1031, .1030, .0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
  }
  vec3 weights(float f) {
    return vec3(.5 * (.5 - f) * (.5 - f), .75 - f * f, .5 * (.5 + f) * (.5 + f));
  }
  float dangerAt(vec2 world, float gain, bool fallout) {
    ivec2 size = textureSize(uGrid, 0);
    vec2 g = (world - uGridCenter) / 16. + vec2(size - 1) * .5;
    g += .16 * vec2(grainAt(world * .07 + 3.), grainAt(world * .07 - 9.));
    vec2 f = g - floor(g + .5);
    vec3 wx = weights(f.x), wy = weights(f.y);
    vec3 sx = vec3(f.x - .5, -2. * f.x, f.x + .5);
    vec3 sy = vec3(f.y - .5, -2. * f.y, f.y + .5);
    ivec2 mid = ivec2(floor(g + .5));
    vec3 dose = vec3(0.);
    for(int y = 0; y < 3; y++) {
      for(int x = 0; x < 3; x++) {
        ivec2 sampleAt = clamp(mid + ivec2(x, y) - 1, ivec2(0), size - 1);
        vec2 reading = texelFetch(uGrid, sampleAt, 0).rg;
        float cell = min(1., gain * (uLive && !fallout ? reading.g : reading.r));
        dose += cell * vec3(wx[x] * wy[y], sx[x] * wy[y], wx[x] * sy[y]);
      }
    }
    float inside = (dose.x - (fallout ? .083 : .17)) * 16. / max(.02, length(dose.yz));
    if (!fallout && abs(inside) < 14.) {
      inside += 9. * grainAt(world * .058 + 17.) + 5. * grainAt(world * .15 - 31.);
    }
    return inside;
  }

  float frothRim(float inside, vec2 p) {
    if (inside < -7. || inside > 26.) return 0.;
    float foam = 0.;
    vec2 wobble = .35 * vec2(grainAt(p * .09), grainAt(p * .09 + 40.));
    for (int k = 0; k < 2; k++) {
      vec2 q = p * (.21 + .17 * float(k)) + wobble;
      vec2 own = taintHash(floor(q) + 13. + 31. * float(k));
      float age = fract(uTime * (.3 + .5 * own.x) + own.y);
      float size = (.10 + .24 * own.x) * (.4 + .6 * age);
      float d = length(fract(q) - .36 - .28 * own.yx);
      float ring = (1. - smoothstep(size - .07, size, d)) * (.35 + .65 * smoothstep(size - .16, size, d));
      foam += ring * step(.35, own.y) * (1. - age * age);
    }
    float strip = exp2(-.01 * (inside - 4.) * (inside - 4.));
    float line = exp2(-.5 * inside * inside);
    return (.60 * line + .75 * strip * foam) * (.75 + .55 * grainAt(p * .13 + uTime * .2));
  }

  // Return premultiplied albedo plus emitted light. The underlying terrain
  // supplies the original surface texture through the uncovered fraction.
  vec4 contamination(vec2 p, bool fallout) {
    float pixel = max(length(dFdx(p)), length(dFdy(p)));
    float gain = uLive ? 1. : uDose * (fallout ? 1. / 1.2 : .17 / .08);
    float inside = dangerAt(p - uDrift * .15, gain, fallout);
    vec2 drift = vec2(grainAt(p * .035 + 5.1), grainAt(p * .035 + 71.7));
    vec2 uv = .5 + ((p - uGridCenter - uDrift) / 16. + drift) / vec2(textureSize(uGrid, 0));
    vec3 reading = texture2D(uGrid, uv).rgb;
    float taint = min(1., gain * (uLive && !fallout ? reading.g : reading.r));
    if (taint < .004 && inside < -12.) return vec4(0.);
    float broad = grainAt(p * .037 + 3.7), mid = grainAt(p * .16 + 11.3);
    float fine = grainAt(p * .83) * (1. - smoothstep(.5, 1.6, pixel));

    if (fallout) {
      float live = smoothstep(0., 12., inside);
      float ash = smoothstep(.03, .75, taint * (1. + .30 * broad));
      float flecks = smoothstep(.10, .42, fine + .6 * mid);
      vec3 bed = mix(vec3(.30, .29, .28), vec3(.115, .108, .105), live) * (.72 + .18 * mid)
        + vec3(.13, .13, .125) * flecks * (.35 + .65 * live);
      float cover = max(.62 * ash, live * mix(.86, .97, smoothstep(12., 26., inside)));
      float crawl = grainAt(p * .11 + vec2(.7, -.5) * uTime) + .6 * grainAt(p * .41 - .9 * uTime);
      float rim = exp2(-.75 * inside * inside) + (inside > 0. ? .26 * exp2(-inside * .15) : 0.);
      rim *= .30 + .85 * smoothstep(-.45, .55, crawl);
      vec3 light = mix(vec3(1.05, .40, .03), vec3(1.35, .92, .22), smoothstep(.45, 1.1, rim)) * rim;
      if (live > 0. && pixel < 1.8) {
        vec2 q = p * .55;
        vec2 own = taintHash(floor(q) + 3.);
        float beat = floor(uTime * 8. + 9. * own.x);
        vec2 roll = taintHash(floor(q) + vec2(beat * 1.37, beat * .71));
        float spot = 1. - smoothstep(.10, .28, length(fract(q) - .3 - .4 * own));
        light += vec3(1.3, .92, .30) * spot * step(1. - .022 * taint * taint * live, roll.x) * (.3 + .9 * roll.y);
      }
      float charred = .8 * min(1., rim);
      return vec4(bed * cover * (1. - charred) + light, cover + (1. - cover) * charred);
    }

    float swirl = grainAt(mat2(.061, -.044, .044, .061) * p + .8 * mid);
    float level = taint + (.80 * swirl + .42 * broad + .16 * mid + .06 * fine) * smoothstep(0., .2, taint);
    float pool = smoothstep(.42, .50 + .02 * pixel, level);
    float depth = smoothstep(.44, .95, level);
    float stain = max(smoothstep(.06, .46, level), smoothstep(0., 10., inside));
    vec3 liquid = mix(vec3(.36, .42, .11), vec3(.13, .20, .05), depth);
    float cover = .46 * stain;
    vec3 color = mix(vec3(.16, .24, .033) * cover, liquid, .86 * pool);
    cover = mix(cover, 1., .86 * pool);
    float rim = pool * (1. - smoothstep(.50, .60, level));
    float skin = grainAt(mat2(.10, -.07, .07, .10) * p + vec2(.13, -.09) * uTime + 1.6 * mid + swirl);
    float oil = 1. - smoothstep(.02, .09 + .02 * pixel, abs(skin));
    color += vec3(.30, .36, .12) * rim * .7 + vec3(.17, .25, .16) * oil * pool * (.4 + .6 * depth);
    if (pixel < 1.4) {
      vec2 q = p * .22;
      vec2 h = taintHash(floor(q) + 7.);
      float age = fract(uTime * (.35 + .4 * h.x) + h.y);
      float r = length(fract(q) - .3 - .4 * h) * 4.5;
      float bubble = 1. - smoothstep(.10, .34, abs(r - (.25 + .95 * age)));
      color += vec3(.42, .52, .16) * bubble * pool * (1. - age) * step(.45, h.x);
    }
    float froth = frothRim(inside, p);
    float foam = min(1., .7 * froth);
    color = mix(color, vec3(.30, .42, .05), foam);
    color += vec3(.05, .10, .01) * pool + vec3(.36, .56, .03) * froth;
    return vec4(color, mix(cover, 1., foam));
  }

  void main() {
    vec2 p = (vGround - uOrigin) / uRadius;
    float r = length(p);
    float limit = uPressure > .001 && !uWater ? max(1.1, uFront + .18) : 1.1;
    if (!uField && r > limit) discard;
    float sight = smoothstep(.50, .95, visibilityAt(vGround));
    if (sight == 0.) discard;
    float coarse = noiseAt(p * 4.3 + uSeed);
    float grain = noiseAt(p * 27. - uSeed);
    float grit = noiseAt(p * 95. + uSeed);
    vec3 glow = vec3(0.);
    vec3 pigment = vec3(0.);
    float opacity = 0.;

    if (uField) {
      vec4 film = contamination(vGround, uFallout);
      if (uLive) {
        vec4 liquid = contamination(vGround, false);
        film = liquid + (1. - liquid.a) * film;
      }
      // Dissolved toxin travels with the host water cells. Leave the
      // river's shading and moving highlights visible through its surface.
      if (uLive || !uFallout) {
        vec2 q = vGround * .06 + vec2(.09, -.14) * uTime;
        vec2 ripple = vec2(grainAt(q), grainAt(q * 1.35 + 1.7));
        vec2 uv = .5 + ((vGround - uGridCenter - uDrift) / 16. + ripple * .45) / vec2(textureSize(uGrid, 0));
        float amount = texture2D(uGrid, uv).b * (uLive ? 1. : uDose);
        float stain = .7 * smoothstep(.01, .72, amount);
        vec3 slick = mix(vec3(.075, .15, .03), vec3(.39, .52, .095), .5 + ripple.x);
        slick += vec3(.20, .23, .05) * (1. - smoothstep(.01, .08, abs(ripple.y)));
        film = mix(film, vec4(slick, 1.), stain);
      }
      glow = film.rgb;
      opacity = film.a;
    } else if (uWater) {
      // Concentric gravity waves follow the initial white spray. Each crest
      // breaks into foam, with a darker trough just outside it.
      float phase = uAge / (uNuclear ? 4.8 : 2.9);
      float wake = noiseAt(p * 9. + vec2(uSeed, .75 * uAge));
      float wave = r + .048 * (coarse - .5) + .024 * (grain - .5) + .038 * (wake - .5);
      float front = sqrt(clamp(phase, 0., 1.));
      float crests = band(wave - front, .042) + .55 * band(wave - front * .78, .026)
                   + .29 * band(wave - front * .56, .022);
      float foam = crests * smoothstep(.14, .84, wake * .80 + .32 * grain);
      float froth = exp(-r * r * 16.) * (1. - smoothstep(.12, .64, phase));
      float fade = (1. - smoothstep(.28, 1., phase)) * (1. - smoothstep(.86, 1.05, r));
      pigment = vec3(.01, .08, .11);
      opacity = fade * (.54 * band(wave - front - .045, .05) + .25 * froth);
      glow = vec3(.62, .92, 1.) * fade * (.19 + .74 * grit) * (foam + 1.7 * froth * grain);
    } else {
      // Angular variation stretches the ejecta into radial streaks. The
      // etched rim cools independently from the short-lived pressure wave.
      float age = uAge / (uNuclear ? 2.35 : 1.);
      vec2 spoke = p / max(.001, r);
      float ejecta = noiseAt(spoke * 8. + uSeed + .75 * grain + .28 * grit);
      float dist = r * (1. + .38 * (coarse - .5) + .3 * (grain - .5) + .19 * (ejecta - .5));
      float soot = 1. - smoothstep(.16, .56, dist);
      float rim = band(dist - .245, .052);
      float cracks = band(ejecta - .46 + .22 * (coarse - .5), .026) * smoothstep(.27, .71, grit);
      float ash = smoothstep(.49, .94, ejecta * .75 + grit * .25) * (1. - smoothstep(.34, .78, dist));
      pigment = mix(vec3(.009, .006, .005), uTint * .23, rim * grain + ash * .45);
      opacity = min(.96, soot * (.83 + .15 * grit) + ash * .78 + rim * .19);
      float hot = exp(-age * 1.46);
      float coal = smoothstep(.53, .88, grain * .64 + grit * .36);
      float ember = rim * (coal * 2.9 + .07) + soot * (cracks * .67 + coal * .72);
      glow = vec3(2.9, .41 + hot * .37, .038) * ember * hot;
      glow += vec3(2.8, 1.26, .32) * exp(-4.5 * age - dist * dist * 6.);

      float front = r - uFront + (coarse - .5) * .047 + (grain - .5) * .024;
      float pressure = uPressure * smoothstep(.0, .17, uFront);
      // Pockets of dense dust behind the leading edge break the crest into
      // irregular arcs. Keep the roll of earth visible through the flash.
      float density = smoothstep(.27, .77, .4 * ejecta + .46 * grain + .14 * grit);
      float shock = band(front, .013 + density * .027) * pressure * (.09 + .83 * density);
      float dust = band(front + .057, .153) * pressure * (.085 + .64 * density);
      pigment = mix(pigment, uTint, dust);
      opacity = min(1., opacity + dust * .8);
      glow += shock * mix(uTint, vec3(1., .91, .72), .42) * (uNuclear ? 1.28 : .86) + dust * uTint * .52;
    }

    // ONE, ONE_MINUS_SRC_ALPHA lets the same pass deposit dark soot and
    // add HDR light to the existing rock, pavement or water underneath.
    gl_FragColor = vec4(pigment * opacity + glow, opacity) * (uStrength * sight);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }
`;
