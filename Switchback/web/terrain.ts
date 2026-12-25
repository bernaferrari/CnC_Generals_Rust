import * as THREE from 'three'
import type { Battlefield } from './types'
import { regions } from './terrain/palette'
import { Scenery } from './terrain/scenery'
import type { Ground } from './terrain/shapes'
import { Surface } from './terrain/surface'
import { beacon, launch, mill, works } from './terrain/landmarks'

type Disk = [number, number, number]

function seed(id: number) {
  let state = Math.imul(id + 1, 0x9e3779b9)
  return () => {
    state ^= state << 13
    state ^= state >>> 17
    state ^= state << 5
    return (state >>> 0) / 4294967296
  }
}

// Approximate the road by closely spaced disks. Reserve the projection of each
// tall prop too, so its silhouette can't hide a build site or the convoy.
function clearance(map: Battlefield, lanes: Ground[][]) {
  const reserved: Disk[] = map.pads.map(([x, z]) => [x, z, 1.13])
  for (const lane of lanes) {
    reserved.push([...lane[1], 1.73], [...lane[lane.length - 1], 1.96])
    for (let i = 1; i < lane.length; i++) {
      const [x, z] = lane[i - 1]
      const dx = lane[i][0] - x
      const dz = lane[i][1] - z
      const n = Math.ceil(Math.hypot(dx, dz) / 0.45)
      for (let j = 0; j < n; j++) reserved.push([x + (dx * j) / n, z + (dz * j) / n, 0.99])
    }
  }

  function available(x: number, z: number, radius: number, height = 0) {
    for (const [a, b, r] of reserved) {
      const dx = Math.abs(x - a)
      const gap = r + radius
      // The camera rotates a quarter-turn for portrait screens.
      if (dx >= gap + height * 0.69) continue
      const dz = Math.max(z - height * 0.69 - b, b - z, 0)
      if (dx * dx + dz * dz < gap * gap) return false
      const portraitX = Math.max(a - x - height * 0.69, x - a, 0)
      if (portraitX * portraitX + (b - z) ** 2 < gap * gap) return false
    }
    return true
  }

  return { available, reserved }
}

export function terrain(map: Battlefield): THREE.Group {
  const p = regions[map.biome]
  const rnd = seed(map.id)
  const floor = new Surface(p, seed(173 + map.id))
  const props = new Scenery(p, floor, rnd)
  const lanes: Ground[][] = map.roads.map((lane) => [[-18, lane[0][1]], ...lane])
  const { available, reserved } = clearance(map, lanes)
  const placed: Disk[] = []
  const vacant = (x: number, z: number, radius: number) =>
    placed.every(([a, b, r]) => (x - a) ** 2 + (z - b) ** 2 > (r + radius) ** 2)

  function tree(x: number, z: number, h: number) {
    const r = h * 0.39
    if (!available(x, z, r, h) || !vacant(x, z, r * 0.64)) return
    props.tree(x, z, h)
    placed.push([x, z, r * 0.61])
  }

  function pond(x: number, z: number, w: number, h: number) {
    const guard: Disk[] = []
    for (let i = -4; i <= 4; ++i) {
      const a = x + ((w - h) * i) / 4
      if (!available(a, z, h * 1.11)) return false
      guard.push([a, z, h])
    }
    floor.pool(x, z, w, h)
    reserved.push(...guard)
    const side = z < 9 ? -1 : 1
    if (p.tree !== 'spire') props.dock(x, z - side * h * 1.14, side)
    if ((map.biome === 2 || map.biome === 3) && h > 1.65) {
      launch(props, x + side * 0.89, z - side * (h - 1.32), map.biome === 3)
    }
    // Accents around the shore are denser than out in the open.
    for (let i = 0; i < 30; i++) {
      const t = rnd() * Math.PI * 2
      const a = x + Math.cos(t) * (w + 1)
      const b = z + Math.sin(t) * (h + 1)
      if (Math.abs(a - x) < 0.9) continue
      tree(a, b, 1.24 + rnd() * 1.25)
      if (available(a, b, 0.31)) props.tuft(a + 0.08, b + 0.06, 0.2 + rnd() * 0.28)
    }
    return true
  }

  function house(x: number, z: number, index = 0) {
    const { biome } = map
    const lighthouse = biome === 3 && index === 0
    const height = lighthouse || biome >= 4 ? 2.45 : 1.23
    if (!available(x, z, 1.32, height) || !vacant(x, z, 1.35)) return false
    floor.shade(x, z, 1.72, 1.34)
    if (lighthouse) beacon(props, x, z)
    else if (biome === 1 || biome === 3) mill(props, x, z, biome === 3)
    else if (biome >= 4) works(props, x, z, biome === 5)
    else props.house(x, z)
    placed.push([x, z, 1.24])
    return true
  }

  if (map.id === 0) {
    pond(3.5, 16.65, 4.5, 3.5)
    pond(20.26, 1.04, 4.53, 2.36)
    house(27.3, 13.7)
    house(29.62, 11.96)
    house(10.76, 15.5)
  } else {
    if (map.id === 3) pond(15.4, 8.67, 2.69, 1.78)
    for (const edge of [0, 18]) {
      for (let i = 0; i < 16; ++i) {
        const x = 2 + rnd() * 28
        const size = (1 - i * 0.037) * (map.biome === 2 ? 3.72 : 2.91)
        if (pond(x, edge + (9 - edge) * 0.08, size * 1.56, size)) break
      }
    }
    let count = 0
    for (let i = 0; i < 70 && count < 3; i++) {
      if (house(rnd() * 31, rnd() * 17, count)) count++
    }
    // The final missions leave very little interior space between the lanes.
    for (let x = 1.5; x < 31 && count < 2; x += 1.5) {
      if (house(x, 1.5, count) || house(x, 17.5, count)) count++
    }
  }

  function mesa(x: number, z: number, size: number) {
    const h = size * (0.67 + rnd() * 0.51)
    if (!available(x, z, size, h) || !vacant(x, z, size * 0.72)) return
    props.rock(x, z, size, h)
    placed.push([x, z, size * 0.78])
    for (let i = 0; i < 6; ++i) {
      const a = rnd() * Math.PI * 2
      const u = x + Math.cos(a) * size
      const v = z + Math.sin(a) * size * 0.91
      const r = size * (0.21 + rnd() * 0.38)
      if (!available(u, v, r, r) || !vacant(u, v, r * 0.29)) continue
      props.rock(u, v, r, r * (0.63 + rnd() * 0.84))
      placed.push([u, v, r * 0.69])
    }
  }

  if (map.id === 0) {
    mesa(1.86, 3.72, 2.75)
    mesa(5.35, 1, 1.91)
    mesa(28.83, 2.39, 2.75)
    mesa(14.54, 19.6, 2.28)
    mesa(28.1, 18.6, 2.19)
  }
  for (let i = 0; i < 120; ++i) {
    const x = rnd() * 46 - 7
    const z = rnd() * 28 - 5
    const edge = x < 4 || x > 28 || z < 3 || z > 16
    mesa(x, z, edge ? 1.18 + rnd() * 2.45 : 0.55 + rnd() * 0.84)
  }
  for (let i = 0; i < 64; ++i) {
    const x = rnd() * 41 - 5
    const z = rnd() * 23 - 2
    const h = 1.32 + rnd() * 1.04
    tree(x, z, h)
    tree(x + 1.05, z + 0.25, h * 0.76)
  }
  if (map.biome === 0 || map.biome === 5) {
    const cactus = (x: number, z: number, h: number) => {
      if (!available(x, z, h * 0.42, h) || !vacant(x, z, h * 0.44)) return
      props.cactus(x, z, h)
      props.wildflowers(x - h * 0.42, z + h * 0.13, h * 0.63)
      placed.push([x, z, h * 0.49])
    }
    if (map.id === 0) {
      cactus(9.18, 8.55, 1.13)
      cactus(18.17, 9.2, 0.93)
      cactus(6.02, 12.65, 0.81)
    }
    for (let i = 0; i < 45; i++) cactus(33 * rnd(), 19 * rnd(), 0.63 + rnd() * 0.53)
  }
  for (let i = 0; i < 320; ++i) {
    const x = rnd() * 41 - 4
    const z = rnd() * 23 - 2
    if (!available(x, z, 0.19) || !vacant(x, z, 0.06)) continue
    const r = 0.095 + rnd() * 0.29
    if (rnd() < 0.45) {
      props.rock(x, z, r, r * 0.83)
      props.rock(x - r, z + r * 0.54, r * 0.53, r * 0.38)
    } else if (i % 3 === 0 && map.biome < 3) {
      props.wildflowers(x, z, r * 2.73)
    } else {
      floor.patch(x, z, 1.4, 0.84, p.patch, 0.46)
      props.tuft(x, z, r)
      props.tuft(x + r * 1.15, z - r * 0.29, r * 0.65)
    }
  }
  floor.roads(lanes)
  const group = new THREE.Group()
  group.add(floor.mesh(), props.mesh())
  return group
}
