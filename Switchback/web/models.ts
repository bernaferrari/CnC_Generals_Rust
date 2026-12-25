import {
  Part,
  model,
  sides,
  white,
  steel,
  glass,
  cyan,
  ink,
  metal,
  ice,
  teal,
  gold,
  rust,
  red,
  rubber,
  scarlet,
} from './models/kit'
export { tower } from './models/towers'
export { enemy } from './models/enemies'

export function headquarters() {
  return model('hq', (group) => {
    const base = new Part()
    base.box(0.02, 0.102, 0, 3.48, 0.205, 3.4, metal, 0.36)
    base.box(0.02, 0.238, 0, 3.32, 0.11, 3.22, steel, 0.338)
    base.box(-1.456, 0.178, 0, 0.655, 0.22, 1.276, ink, 0.054, 0, 0.259)
    for (const s of sides) {
      base.box(-1.469, 0.316, 0.55 * s, 0.592, 0.041, 0.079, gold, 0.012, 0, 0.259)
      base.box(0.027, 0.56, s * 1.41, 2.789, 0.547, 0.322, white, 0.114)
      for (const x of [-1.103, 0, 1.103]) {
        base.box(x, 0.542, s * 1.415, 0.327, 0.66, 0.424, teal, 0.064)
        base.box(x, 0.895, s * 1.415, 0.246, 0.055, 0.326, cyan, 0.039)
      }
      base.box(-1.372, 0.618, 0.963 * s, 0.492, 0.676, 0.674, white, 0.089)
      base.box(-1.372, 0.995, 0.963 * s, 0.482, 0.123, 0.666, cyan, 0.087)
      base.drum(-1.368, 1.05, 0.954 * s, 0.167, 0.068, ink)
      base.drum(-1.368, 1.116, 0.954 * s, 0.128, 0.081, ice)
    }

    // Roller door and the overhanging operations deck.
    base.box(0.013, 0.708, 0, 2.326, 0.872, 2.361, metal, 0.19)
    base.box(-1.152, 0.699, 0, 0.073, 0.812, 1.262, ink)
    for (let k = 0; k < 5; k++) base.box(-1.194, 0.37 + 0.139 * k, 0, 0.049, 0.087, 1.053, steel)
    base.box(0.005, 1.164, 0, 2.536, 0.228, 2.522, white, 0.178)
    base.box(-1.272, 1.2, 0, 0.067, 0.087, 0.922, cyan)
    base.box(0.027, 1.43, -0.08, 1.964, 0.44, 1.947, glass, 0.27)
    for (const s of sides) {
      base.box(0.043, 1.424, s * 0.888 - 0.08, 1.32, 0.061, 0.212, ice)
      base.box(-0.938, 1.43, s * 0.453 - 0.08, 0.076, 0.376, 0.095, metal)
      base.box(-0.558, 1.43, s * 0.947 - 0.08, 0.092, 0.393, 0.099, metal)
    }
    base.box(0.026, 1.688, -0.08, 2.201, 0.163, 2.169, white, 0.283)
    base.box(0.026, 1.791, -0.08, 2.116, 0.092, 2.071, cyan, 0.258)
    for (const s of sides) {
      base.box(-0.637, 1.856, 0.194 * s, 0.409, 0.054, 0.13, white, 0.02, s * 0.626)
      base.box(-0.245, 1.856, 0.194 * s, 0.409, 0.054, 0.13, white, 0.02, s * 0.626)
    }
    for (const x of [0.205, 0.391, 0.577, 0.763]) {
      base.box(x, 1.866, 0.625, 0.096, 0.111, 0.381, ink)
    }
    base.drum(0.418, 1.839, -0.397, 0.478, 0.149, white, 0.409, metal)
    base.drum(0.418, 1.988, -0.397, 0.219, 0.57, ink, 0.146)
    base.drum(0.418, 2.162, -0.397, 0.223, 0.104, gold)
    const dish = new Part()
    dish.dish(0.823, white, teal)
    dish.mount(group, 'radar', 0.418, 2.576, -0.397)

    // Signal mast. The flag mesh's origin is its hoist.
    base.drum(-1.302, 1.024, -1.061, 0.15, 0.253, metal)
    base.drum(-1.302, 1.249, -1.061, 0.062, 1.877, steel, 0.039)
    base.drum(-1.302, 3.093, -1.061, 0.079, 0.111, gold)
    const flag = new Part()
    for (let i = 0; i < 6; i++) {
      const a = i * 0.9,
        x = 0.092 + i * 0.173,
        z = 0.096 * Math.sin(a)
      flag.box(
        x,
        0.048 * Math.sin(a),
        z,
        0.212,
        0.585,
        0.061,
        i === 4 ? white : cyan,
        0,
        -0.44 * Math.cos(a),
      )
    }
    flag.mount(group, 'flag', -1.302, 2.724, -1.061)
    base.mount(group, 'outpost')
  })
}

export function entrance() {
  return model('gate', (group) => {
    const gate = new Part()
    gate.box(0, 0.036, 0, 1.147, 0.067, 1.971, rubber, 0.069)
    for (const s of sides) {
      const z = s * 0.968
      gate.box(0, 0.237, z, 1.438, 0.429, 0.525, rust, 0.106)
      gate.box(0, 0.487, z, 1.245, 0.129, 0.45, scarlet, 0.075)
      gate.box(-0.272, 0.823, z, 0.545, 0.702, 0.405, rubber, 0.066)
      gate.box(-0.272, 1.18, z, 0.593, 0.19, 0.47, red, 0.074)
      gate.drum(-0.274, 1.276, z, 0.132, 0.165, scarlet, 0.105, gold)
      gate.box(0.32, 0.568, z, 0.574, 0.062, 0.364, rubber)
      for (const x of [0.145, 0.355, 0.565]) {
        gate.box(x, 0.614, z, 0.093, 0.029, 0.363, gold, 0, -0.357)
      }
      for (const x of [-0.328, 0.113]) {
        gate.box(x, 0.083, 0.268 * s, 0.645, 0.041, 0.155, x > 0 ? scarlet : red, 0, s * 0.797)
      }
    }
    gate.mount(group, 'checkpoint')
  })
}
