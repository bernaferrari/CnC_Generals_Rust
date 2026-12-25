import { Part, sides, model, metal, ink, glass, steel, white, cyan, ice, teal, gold } from './kit'

// All turrets rotate about one shared vertical axis. Advanced variants exchange
// the silhouette of the weapon as well as the colour of its identification band.
export function tower(kind: number, level: number, branch: number) {
  return model(`tower/${kind}/${level}/${branch}`, (group) => {
    const base = new Part(),
      head = new Part()
    const band = level === 3 ? gold : cyan
    base.drum(0, 0.04, 0, 0.77, 0.16, ink, 0.72, metal, 12)
    base.drum(0, 0.2, 0, 0.68, 0.27, teal, 0.56, cyan, 12)
    base.drum(0, 0.47, 0, 0.55, 0.08, band, 0.55, ink, 12)
    base.drum(0, 0.55, 0, 0.39, 0.16, metal, 0.39, steel)
    for (let i = 0; i < 4; i++) {
      const a = Math.PI * (0.25 + i / 2),
        x = Math.cos(a),
        z = -Math.sin(a)
      base.box(0.56 * x, 0.31, 0.56 * z, 0.31, 0.31, 0.33, white, 0.055, a, -0.37)
      base.box(0.63 * x, 0.43, 0.63 * z, 0.13, 0.053, 0.31, band, 0, a, -0.37)
      if (level >= 2) {
        base.box(0.66 * x, 0.17, 0.66 * z, 0.3, 0.18, 0.42, metal, 0.065, a)
        base.box(0.69 * x, 0.257, 0.69 * z, 0.15, 0.035, 0.26, band, 0, a)
      }
    }
    if (level >= 2) {
      base.drum(0, 0.57, 0, 0.48, 0.09, band, 0.46)
      for (const s of sides) {
        head.box(-0.33, 0.89, s * 0.42, 0.3, 0.41, 0.23, ink, 0.04)
        head.box(-0.33, 1.1, s * 0.42, 0.29, 0.087, 0.22, band, 0.04)
      }
    }
    const mount = [autocannon, mortar, cryo, railgun, tesla, missiles][kind]
    mount(head, branch, band)
    base.mount(group, 'foundation')
    head.mount(group, 'turret')
  })
}

function autocannon(gun: Part, branch: number, band: number) {
  gun.box(-0.095, 0.92, 0, 0.89, 0.49, 0.95, ink, 0.16)
  gun.box(-0.13, 1.16, 0, 0.73, 0.19, 0.85, white, 0.13)
  gun.box(-0.13, 1.27, 0, 0.69, 0.045, 0.19, cyan)
  gun.box(-0.22, 1.33, 0, 0.23, 0.12, 0.34, glass, 0.04)
  gun.box(-0.095, 1.34, 0, 0.028, 0.085, 0.24, ice)
  for (const s of sides) {
    const z = s * 0.255
    gun.box(-0.01, 0.95, s * 0.465, 0.68, 0.35, 0.16, band, 0.05)
    gun.tube([0.15, 1, z], [0.57, 1.05, z], 0.16, metal, 0.125, steel)
    const barrels = branch === 1 ? [0.085, -0.085] : [0]
    const r = branch === 2 ? 0.119 : 0.067
    for (const d of barrels) {
      gun.tube([0.47, 1.03 + d, z], [1.13, 1.11 + d, z], r, ink)
      gun.tube([0.9, 1.08 + d, z], [1.08, 1.105 + d, z], r * 1.32, branch ? band : steel, r * 1.35, ink)
    }
  }
}

function mortar(gun: Part, branch: number, band: number) {
  gun.drum(0, 0.65, 0, 0.51, 0.34, metal, 0.44, ink)
  for (const s of sides) {
    gun.box(-0.08, 0.95, s * 0.42, 0.69, 0.56, 0.23, white, 0.08, 0, 0.31)
    gun.tube([0, 0.97, s * 0.45], [0, 0.97, s * 0.62], 0.21, teal, 0.17, band)
  }
  for (const z of branch === 1 ? [-0.23, 0.23] : [0]) {
    const r = branch === 1 ? 0.215 : branch === 2 ? 0.42 : 0.35
    gun.tube([-0.2, 0.78, z], [0.29, 1.59, z], r * 1.14, ink, r * 0.88)
    gun.tube([-0.06, 1, z], [0.175, 1.39, z], r * 1.09, cyan, r)
    gun.tube([0.19, 1.4, z], [0.355, 1.7, z], r * 1.08, metal, r * 1.08, steel)
    gun.tube([0.2, 1.45, z], [0.281, 1.575, z], r * 1.1, band)
    gun.tube([0.36, 1.71, z], [0.37, 1.725, z], r * 0.79, ink, r * 0.79, 0x120f1c)
  }
}

function cryo(gun: Part, branch: number, band: number) {
  gun.drum(0, 0.66, 0, 0.54, 0.29, white, 0.49, teal)
  gun.drum(0, 0.95, 0, 0.42, 0.18, ink, 0.45, cyan)
  const fins = branch === 1 ? 6 : 4
  for (let i = 0; i < fins; i++) {
    const a = Math.PI * ((2 * i) / fins + 0.25),
      x = Math.cos(a),
      z = -Math.sin(a)
    gun.box(0.47 * x, 1.18, 0.47 * z, 0.19, 0.73, 0.235, white, 0.04, a, -0.38)
    gun.box(0.595 * x, 1.526, 0.595 * z, 0.197, 0.115, 0.24, band, 0.04, a, -0.38)
  }
  const radius = branch === 2 ? 0.43 : 0.345
  gun.drum(0, 1, 0, 0.16, 0.46, 0x18b7ef, radius, ice, 6)
  gun.drum(0, 1.46, 0, radius, 0.43, ice, 0.028, white, 6)
}

function railgun(gun: Part, branch: number, band: number) {
  gun.box(-0.1, 0.94, 0, 0.92, 0.5, 0.72, ink, 0.12)
  for (const s of sides) {
    gun.box(-0.2, 1.08, s * 0.31, 0.92, 0.39, 0.22, white, 0.06)
    gun.box(-0.43, 1.28, s * 0.31, 0.23, 0.038, 0.208, band)
    gun.box(0.81, 1.14, s * 0.14, 1.47, 0.2, 0.148, metal, 0.025, 0, 0.14)
    gun.box(1.45, 1.23, s * 0.14, 0.26, 0.29, 0.18, band, 0.035, 0, 0.14)
    if (branch === 2) gun.box(0.68, 1.14, s * 0.32, 1.08, 0.105, 0.11, ink, 0.03, 0, 0.14)
  }
  gun.box(0.69, 1.15, 0, 1.51, 0.13, 0.17, branch === 1 ? gold : ice, 0, 0, 0.14)
  gun.tube([-0.55, 1.3, 0], [0.15, 1.36, 0], 0.14, teal, 0.145, glass)
  gun.tube([0.16, 1.36, 0], [0.19, 1.36, 0], 0.095, ice)
}

function tesla(gun: Part, branch: number, band: number) {
  const arc = 0xb29aff
  gun.drum(0, 0.68, 0, 0.52, 0.29, white, 0.42, ink)
  gun.drum(0, 0.97, 0, 0.19, 0.73, arc)
  for (let i = 0; i < 3; i++) {
    const r = 0.46 - 0.082 * i
    gun.drum(0, 0.99 + i * 0.211, 0, r, 0.12, metal, r, i === 2 ? band : teal, 12)
  }
  const count = branch === 1 ? 3 : 1
  for (let i = 0; i < count; i++) {
    const a = (2 * Math.PI * i) / count
    const x = count === 1 ? 0 : 0.31 * Math.cos(a),
      z = count === 1 ? 0 : 0.31 * Math.sin(a)
    const r = branch === 1 ? 0.155 : branch === 2 ? 0.34 : 0.26
    gun.tube([0, 1.36, 0], [x, 1.72, z], 0.072, metal)
    gun.drum(x, 1.59, z, 0.088, 0.13, 0x9655f6, r, arc)
    gun.drum(x, 1.72, z, r, 0.175, arc, r * 0.52, ice)
  }
}

function missiles(gun: Part, branch: number, band: number) {
  gun.box(0, 0.96, 0, 0.57, 0.54, 1.06, metal, 0.055)
  const a = 0.74
  for (const s of sides) {
    const z = s * 0.35
    gun.box(0, 1.14, z, 1.1, 0.63, 0.58, white, 0.045, 0, a)
    gun.box(-0.069, 1.08, z, 0.26, 0.661, 0.618, band, 0.04, 0, a)
    gun.box(0.394, 1.5, z, 0.14, 0.68, 0.62, ink, 0.035, 0, a)
    for (const side of branch === 2 ? [0] : [-0.14, 0.14]) {
      for (const h of branch === 1 ? [-0.195, 0, 0.195] : [-0.14, 0.14]) {
        const x = 0.455 - h * Math.sin(a),
          y = 1.555 + h * Math.cos(a)
        gun.tube(
          [x, y, z + side],
          [x + 0.099, y + 0.09, z + side],
          branch === 2 ? 0.139 : 0.096,
          0xff682e,
          0.051,
          gold,
        )
      }
    }
  }
}
