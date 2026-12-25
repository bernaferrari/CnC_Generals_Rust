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

  // Distance between the two nearest Voronoi sites vanishes along a fault.
  // Distort the cells with static grain, keeping the fracture pattern fixed
  // as the light moves along it.
  float fractures(vec2 p) {
    vec2 tile = floor(p);
    vec2 nearest = vec2(8.);
    for (int z = -1; z <= 1; z++) {
      for (int x = -1; x <= 1; x++) {
        vec2 d = vec2(float(x), float(z));
        vec2 seed = tile + d;
        vec2 site = vec2(scatter(seed), scatter(seed + 29.43));
        vec2 delta = d + .12 + .76 * site - fract(p);
        float s = dot(delta, delta);
        nearest = vec2(min(nearest.x, s), min(nearest.y, max(nearest.x, s)));
      }
    }
    nearest = sqrt(nearest);
    return nearest.y - nearest.x;
  }

  void main() {
    vec2 p = (vGround - uOrigin) / uRadius;
    float r = length(p);
    float limit = uPressure > .001 && !uWater ? max(1.1, uFront + .18) : 1.1;
    if (r > limit) discard;
    float sight = smoothstep(.50, .95, visibilityAt(vGround));
    if (sight == 0.) discard;
    float coarse = noiseAt(p * 4.3 + uSeed);
    float grain = noiseAt(p * 27. - uSeed);
    float grit = noiseAt(p * 95. + uSeed);
    vec3 glow = vec3(0.);
    vec3 pigment = vec3(0.);
    float opacity = 0.;

    if (uFallout) {
      // Scorched slabs split into veins of hot glass. Only scattered lengths
      // glow at a time, fading into stray flecks towards the fallout boundary.
      vec2 warp = vec2(coarse, noiseAt(p * 5. - uSeed)) + .21 * vec2(grain, 1. - grain);
      float gap = fractures(p * 7.8 + uSeed + warp * .84 + .045 * grit);
      float edge = r + .35 * (coarse - .5) + .14 * (grain - .5);
      float mask = (1. - smoothstep(.42, .99, edge)) * (1. - smoothstep(.9, 1.07, r));
      float pulse = .5 + .5 * sin(2.7 * uTime - r * 11. + 7. * coarse);
      float activeVeins = smoothstep(.29, .68, .55 * grain + .23 * grit + .22 * pulse);
      float rim = band(gap, .14);
      float core = band(gap, .021);
      float charred = 1. - smoothstep(.16, .86, edge);
      pigment = mix(vec3(.012, .01, .007), uTint * .04, grain);
      opacity = mask * min(.92, .12 + .57 * charred + .34 * rim + .12 * grit);
      float light = (.28 + 1.74 * pulse) * core + .21 * rim;
      glow = uTint * mask * (activeVeins * light + .08 * grain + .23 * pow(grit, 9.));
    } else if (uField) {
      // Slowly receding wet patches and fine deposits. Their contours stay
      // rooted on the ground as the brighter fluid moves through them.
      float t = uTime * .23;
      vec2 drift = vec2(t, .5 * t);
      float curls = noiseAt(p * 7. + drift + coarse * 2. + uSeed);
      float pools = noiseAt(p * 13. - drift + curls);
      float edge = r + .43 * (coarse - .5) + .22 * (curls - .5) + .08 * (grain - .5);
      float mask = (1. - smoothstep(.53, .95, edge)) * (1. - smoothstep(.88, 1.08, r));
      float liquid = smoothstep(.28, .64, .5 * pools + .28 * curls + .22 * coarse);
      float crust = band(liquid - .48 + .12 * (grit - .5), .13);
      float pulse = .72 + .28 * sin(t * 7. + curls * 5. + r * 9.);
      pigment = uTint * (.018 + .12 * liquid);
      opacity = (.26 + .43 * liquid + .17 * grain) * mask;
      glow = uTint * mask * (.065 + .25 * liquid + .24 * crust + .38 * pow(pools, 4.)) * pulse;
      glow += uTint * .16 * exp(-4. * r * r) * (1. - smoothstep(.8, 1., r));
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
