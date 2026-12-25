import {
  Part,
  sides,
  model,
  ink,
  glass,
  steel,
  white,
  cyan,
  ice,
  gold,
  rubber,
  iron,
  red,
  scarlet,
  rust,
} from './kit'

export function enemy(kind: number) {
  return model(`enemy/${kind}`, (group) => {
    const body = new Part()
    switch (kind) {
      case 0:
        scout(body)
        break
      case 1:
        bike(body)
        break
      case 2:
        tank(body, false)
        break
      case 3:
        shield(body)
        break
      case 4:
        rescue(body)
        break
      case 5: {
        drone(body)
        const rotor = new Part()
        for (let i = 0; i < 3; i++) {
          const a = (i * 2 * Math.PI) / 3
          rotor.box(0.37 * Math.cos(a), 0, -0.37 * Math.sin(a), 0.69, 0.035, 0.105, rubber, 0.025, a)
          rotor.box(0.65 * Math.cos(a), 0.021, -0.65 * Math.sin(a), 0.101, 0.017, 0.1, gold, 0, a)
        }
        rotor.drum(0, -0.035, 0, 0.132, 0.12, red, 0.076, white)
        rotor.mount(group, 'rotor', 0, 1.29)
        break
      }
      case 6: {
        jammer(body)
        const dish = new Part()
        dish.dish(0.312, 0xd6afff, 0x7d38e2)
        dish.mount(group, 'radar', -0.24, 0.91)
        break
      }
      case 7:
        tank(body, true)
        break
    }
    body.mount(group, 'hull')
  })
}

function tires(body: Part, xs: number[], radius: number, halfWidth: number) {
  for (const x of xs) {
    for (const s of sides) {
      const z = s * halfWidth
      body.tube([x, radius, z - s * 0.155], [x, radius, z], radius, rubber)
      body.tube([x, radius, z], [x, radius, z + s * 0.018], radius * 0.6, iron, radius * 0.48, steel)
    }
  }
}

function scout(body: Part) {
  tires(body, [-0.33, 0.34], 0.165, 0.367)
  body.box(0, 0.216, 0, 1.06, 0.165, 0.519, rust, 0.073)
  body.box(0.01, 0.342, 0, 1.02, 0.147, 0.606, scarlet, 0.088)
  body.box(-0.107, 0.486, 0, 0.526, 0.212, 0.507, glass, 0.069)
  body.box(0.147, 0.469, 0, 0.048, 0.18, 0.435, ink, 0.015, 0, 0.243)
  body.box(-0.153, 0.596, 0, 0.419, 0.076, 0.542, red, 0.056)
  body.box(0.366, 0.422, 0, 0.24, 0.021, 0.105, gold)
  body.box(0.516, 0.251, 0, 0.097, 0.078, 0.66, iron, 0.025)
  for (const s of sides) body.box(0.514, 0.36, s * 0.166, 0.038, 0.065, 0.108, white)
  body.tube([-0.475, 0.407, -0.151], [-0.565, 0.735, -0.151], 0.019, rubber)
}

function bike(body: Part) {
  for (const x of [-0.31, 0.31]) {
    body.tube([x, 0.158, -0.095], [x, 0.158, 0.095], 0.158, rubber, 0.158, iron)
    for (const s of sides) body.tube([x, 0.158, 0.11 * s], [x * 0.52, 0.358, 0.11 * s], 0.041, steel)
  }
  body.box(0, 0.284, 0, 0.74, 0.162, 0.271, red, 0.053)
  body.box(0.264, 0.395, 0, 0.263, 0.183, 0.309, scarlet, 0.065, 0, -0.29)
  body.box(0.391, 0.412, 0, 0.036, 0.068, 0.134, white)
  for (const s of sides) {
    body.box(-0.242, 0.285, s * 0.158, 0.245, 0.135, 0.094, iron, 0.03)
    body.tube([-0.041, 0.462, 0.129 * s], [0.186, 0.417, 0.195 * s], 0.054, rubber)
  }
  body.box(-0.105, 0.427, 0, 0.259, 0.23, 0.293, iron, 0.059, 0, -0.38)
  body.drum(0.02, 0.488, 0, 0.137, 0.146, rubber, 0.154, gold, 7)
  body.drum(0.02, 0.61, 0, 0.164, 0.116, gold, 0.088, scarlet, 7)
}

function tank(body: Part, boss: boolean) {
  const w = boss ? 1.88 : 1.18,
    d = boss ? 1.38 : 0.86,
    h = boss ? 0.51 : 0.34
  body.box(0, h * 0.77, 0, w * 0.96, h, d * 0.71, rust, 0.114)
  body.box(0, h * 1.21, 0, w * 0.86, h * 0.41, d * 0.77, red, 0.108)
  for (const s of sides) {
    const z = s * d * 0.388
    body.box(0, h / 2, z, w, h, d * 0.265, rubber, 0.078)
    body.box(0, h + 0.039, z, w * 0.89, 0.111, d * 0.245, iron, 0.043)
    for (let i = -2; i <= 2; i++) {
      body.box(i * w * 0.17, h + 0.105, z, w * 0.142, 0.061, d * 0.236, boss ? red : rust, 0.013)
    }
    body.box(w * 0.439, h * 0.993, z, 0.075, 0.104, d * 0.174, gold)
    if (boss) {
      body.box(-0.179, 0.872, z, 0.99, 0.353, 0.31, iron, 0.072)
      for (let i = 0; i < 3; i++) {
        body.drum(-0.466 + i * 0.285, 1.048, z, 0.116, 0.043, rubber, 0.117, gold, 6)
      }
      body.box(0.899, 0.361, z, 0.227, 0.734, 0.465, red, 0.07, 0, 0.283)
      body.box(0.914, 0.694, z, 0.23, 0.069, 0.445, gold, 0.06, 0, 0.283)
    }
  }
  body.drum(-0.041, h * 1.399, 0, d * 0.347, 0.098, rubber)
  body.box(-0.066, h * 1.86, 0, w * 0.545, h * 0.744, d * 0.604, boss ? rust : scarlet, 0.106)
  body.box(-0.088, h * 2.234, 0, w * 0.398, 0.086, d * 0.501, boss ? scarlet : red, 0.056)
  body.drum(-0.149, h * 2.31, 0, d * 0.15, 0.086, iron, d * 0.136, boss ? gold : rust)
  for (const z of boss ? [-0.186, 0.186] : [0]) {
    body.tube([0.096, h * 1.93, z], [w * 0.756, h * 2.08, z], h * 0.221, iron, h * 0.185)
    body.tube([w * 0.236, h * 1.934, z], [w * 0.39, h * 1.99, z], h * 0.312, red)
    body.tube(
      [w * 0.631, h * 2.058, z],
      [w * 0.785, h * 2.089, z],
      h * 0.266,
      boss ? gold : rubber,
      h * 0.251,
      rubber,
    )
  }
}

function truck(body: Part) {
  tires(body, [-0.45, -0.083, 0.413], 0.17, 0.389)
  body.box(-0.024, 0.264, 0, 1.26, 0.199, 0.58, rust, 0.061)
  body.box(0.358, 0.394, 0, 0.518, 0.166, 0.663, red, 0.061)
  body.box(0.363, 0.521, 0, 0.429, 0.231, 0.576, glass, 0.068)
  body.box(0.335, 0.662, 0, 0.455, 0.087, 0.621, scarlet, 0.059)
  body.box(0.605, 0.238, 0, 0.075, 0.105, 0.723, iron)
  for (const s of sides) body.box(0.614, 0.398, s * 0.211, 0.034, 0.065, 0.138, gold)
}

function shield(body: Part) {
  truck(body)
  body.box(-0.273, 0.467, 0, 0.726, 0.289, 0.657, iron, 0.089)
  for (const s of sides) {
    body.box(-0.238, 0.578, s * 0.327, 0.74, 0.369, 0.13, red, 0.041)
    body.box(-0.238, 0.766, s * 0.327, 0.509, 0.05, 0.116, gold)
  }
  body.drum(-0.254, 0.599, 0, 0.301, 0.178, ink, 0.26, gold, 6)
  body.drum(-0.254, 0.773, 0, 0.199, 0.189, 0x2484ff, 0.108, ice, 6)
  body.box(0.64, 0.552, 0, 0.119, 0.41, 0.843, iron, 0.053, 0, 0.303)
  body.box(0.582, 0.759, 0, 0.128, 0.052, 0.857, cyan, 0.017)
}

function rescue(body: Part) {
  truck(body)
  body.box(-0.269, 0.55, 0, 0.738, 0.471, 0.685, red, 0.079)
  body.box(-0.269, 0.799, 0, 0.749, 0.11, 0.699, white, 0.065)
  body.box(-0.256, 0.866, 0, 0.474, 0.038, 0.164, 0x069f69)
  body.box(-0.256, 0.868, 0, 0.159, 0.04, 0.465, 0x069f69)
  for (const s of sides) body.drum(0.367, 0.708, 0.172 * s, 0.075, 0.078, ice)
}

function drone(body: Part) {
  body.box(0, 0.965, 0, 0.806, 0.312, 0.517, red, 0.145)
  body.box(0.315, 0.97, 0, 0.339, 0.243, 0.413, glass, 0.132)
  body.box(0.469, 0.957, 0, 0.043, 0.091, 0.193, gold)
  body.box(-0.584, 1.018, 0, 0.561, 0.081, 0.104, iron, 0.026, 0, -0.151)
  body.box(-0.819, 1.112, 0, 0.155, 0.255, 0.071, scarlet, 0.02, 0, 0.228)
  body.drum(0, 1.109, 0, 0.079, 0.17, rubber)
  for (const s of sides) {
    body.box(-0.084, 0.927, s * 0.316, 0.174, 0.089, 0.291, iron)
    body.tube([-0.259, 0.922, s * 0.425], [0.169, 0.922, s * 0.425], 0.091, scarlet, 0.074, rubber)
  }
}

function jammer(body: Part) {
  truck(body)
  body.box(-0.276, 0.499, 0, 0.721, 0.302, 0.669, rust, 0.078)
  body.box(-0.276, 0.662, 0, 0.709, 0.078, 0.661, iron, 0.051)
  body.drum(-0.239, 0.698, 0, 0.108, 0.209, rubber)
  for (const s of sides) {
    body.tube([-0.567, 0.641, 0.251 * s], [-0.656, 1.09, 0.251 * s], 0.027, rubber)
    body.drum(-0.656, 1.09, 0.251 * s, 0.042, 0.067, 0xc288ff)
  }
}
