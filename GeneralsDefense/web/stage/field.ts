// Lay the authored convoy routes onto the skirmish's real height field.
// RoadAndBridgeRenderer clips each W3D road strip to the underlying triangles.
import type {
  WireRoadSegment,
  WireWorld,
  WireWorldProp,
} from '../../../GeneralsThree/src/protocol/types'
import type { Site } from '../operation'
import type { Battlefield, Point } from '../../../Switchback/web/types'

type Ground = (point: Point) => Point

function clearance(point: Point, route: Point[]) {
  let nearest = Infinity
  for (let i = 1; i < route.length; i++) {
    const [x, z] = route[i - 1]
    const dx = route[i][0] - x,
      dz = route[i][1] - z
    const t = Math.max(0, Math.min(1, ((point[0] - x) * dx + (point[1] - z) * dz) / (dx * dx + dz * dz)))
    nearest = Math.min(nearest, Math.hypot(point[0] - x - t * dx, point[1] - z - t * dz))
  }
  return nearest
}

function roads(map: Battlefield, ground: Ground, scale: number, snow: boolean) {
  const segments: WireRoadSegment[] = []
  const used = new Set<string>()
  for (const route of map.roads) {
    // Extend each approach past the camera so columns arrive along the road.
    const points: Point[] = [[-12, route[0][1]], ...route]
    for (let i = 1; i < points.length; i++) {
      const key = [points[i - 1].join(), points[i].join()].sort().join('/')
      if (used.has(key)) continue
      used.add(key)
      const [x, z] = ground(points[i - 1]),
        [u, v] = ground(points[i])
      segments.push({
        templateName: snow ? 'DirtRoadSnow' : 'DirtRoad4',
        textureName: snow ? 'TRDirtRoad5.tga' : 'TRDirtRoad4.tga',
        from: [x, 0, z],
        to: [u, 0, v],
        width: scale * 3.64,
        widthInTexture: 0.95,
        roadTypeId: 53,
        startIsAngled: false,
        startIsJoin: false,
        endIsAngled: false,
        endIsJoin: false,
        curveRadius: 1.5,
      })
    }
  }
  return segments
}

function scenery(
  landmarks: Point[],
  sites: Site[],
  map: Battlefield,
  ground: Ground,
  scale: number,
  snow: boolean,
) {
  const props: WireWorldProp[] = []
  let seed = 9371 + 7351 * map.id
  function random() {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
    return seed / 4294967296
  }
  const desert = !snow && [0, 4].includes(map.biome)
  const tree = snow ? 'PTPine03_s' : desert ? 'PTXPALM01' : 'PTPine01'
  const tree2 = snow ? 'PTPine01_s' : desert ? 'PTXPALM02' : 'PTDogwod03'
  const bush = snow ? 'PTBush12' : 'PTBush01'
  const town = snow ? 'CBGPub02' : desert ? 'CBMogdis02' : 'CBIndWhs01'
  const occupied: [number, number, number][] = sites.map(([x, z]) => [x, z, 0.82])
  for (const lane of map.roads) occupied.push([...lane[0], 1.45])
  occupied.push([...map.roads[0].at(-1)!, 2.3])
  function scatter(
    key: string,
    x: number,
    z: number,
    size: number,
    radius: number,
    angle: number,
    foliage = false,
    sink = 0,
    reserved = false,
  ) {
    if (!reserved && occupied.some(([a, b, r]) => Math.hypot(x - a, z - b) < r + radius)) return false
    if (
      !reserved &&
      map.roads.some(
        (lane) =>
          clearance([x, z], lane) < 1.64 + radius ||
          (x < 1.5 && Math.abs(z - lane[0][1]) < 1.64 + radius),
      )
    )
      return false
    occupied.push([x, z, radius])
    const [east, south] = ground([x, z])
    // The prop renderer adds terrain elevation and removes its normalized
    // channel. Sink the foundations slightly so corners never float.
    props.push({
      templateName: key,
      modelKey: key,
      position: [east, -sink, south],
      orientation: angle,
      scale: (size * scale) / 25,
      isTree: foliage,
    })
    return true
  }

  const [bx, bz] = map.roads[0].at(-1)!
  // Short segments hug uneven ground better than one long retaining wall.
  for (const sign of [-1, 1]) {
    for (let i = 0; i < 5; i++) {
      scatter(
        i % 2 ? 'CBSandBW1' : 'CBSandBW2',
        bx - 0.4 + i * 1.19,
        bz + sign * 3.33,
        1.1,
        0.55,
        0,
        false,
        1.2,
        true,
      )
    }
    for (let i = 0; i < 2; i++) {
      scatter(
        'CBSandBW1',
        bx - 1.35,
        bz + sign * (1.67 + i * 1.11),
        1.08,
        0.52,
        Math.PI / 2,
        false,
        0.9,
        true,
      )
    }
    scatter('PMUNCrate', bx - 0.55, bz + sign * 2.59, 1.05, 0.31, 0.15, false, 0.55, true)
  }

  // The server reserves the same clearings in the construction survey.
  // The largest site occupies a terrace overlooking the battlefield.
  for (const [i, [x, z]] of landmarks.entries()) {
    const key = ['ZBODerrick', town, 'PMTOWER2', town, 'PMTent'][i]
    const yaw = 0.15 + random() * 0.45
    const size = key === 'CBIndWhs01' ? 0.34 : key === town ? 0.64 : i === 0 ? 1.05 : 0.83
    scatter(key, x, z, size, i === 0 ? 0.86 : 0.64, yaw, false, 1.8, true)
    for (let k = 0; k < 9; k++) {
      const angle = yaw + k * 2.4
      const r = i === 0 ? 1.18 : 0.91
      const model = k === 0 ? tree : k === 1 ? 'PMTent' : k % 2 === 0 ? 'PMUNCrate' : bush
      const shrub = model === tree || model === bush
      scatter(
        model,
        x + Math.cos(angle) * r,
        z + Math.sin(angle) * r,
        shrub ? 0.8 : 0.72,
        0.21,
        yaw,
        shrub,
        0.8,
      )
    }
  }

  // A refinery, two villages and a supply depot frame the playable area.
  // Keep large landmarks on the edges, especially on multi-lane maps.
  const villages: Point[] = [
    [3.7, 2],
    [29.5, 2.6],
    [3, 15.9],
    [28.9, 16.1],
    [15, -1.25],
    [11.5, 19.2],
  ]
  for (const [i, [cx, cz]] of villages.entries()) {
    const landmark = [town, town, town, 'PMTOWER2', town, 'PMTent'][i]
    const yaw = random() * 0.65 - 0.3
    for (let n = 0; n < 7; n++) {
      if (scatter(landmark, cx + random() * 2.8 - 1.4, cz + random() * 2.2 - 1.1, 0.87, 1.55, yaw)) break
    }
    for (let j = 0; j < 4; j++) {
      const a = yaw + (Math.PI * j) / 2
      const x = cx + Math.cos(a) * 2.55,
        z = cz + Math.sin(a) * 2.4
      scatter(j === 1 ? town : 'PMTent', x, z, j === 1 ? 0.74 : 1, j === 1 ? 1.18 : 0.64, a)
      scatter('PMUNCrate', x - 0.8, z + 0.7, 0.88, 0.31, a)
    }
  }

  // Rock faces and low brush cluster around the base of the cut. Embed
  // their downhill edges in the slope, leaving room for road traffic.
  for (let i = 0; i < 160; i++) {
    const x = random() * 34 - 1,
      z = random() * 20 - 1
    const d = Math.min(...map.roads.map((road) => clearance([x, z], road)))
    if (d < 2.02 || d > 3.9 || Math.sin(x * 1.2 - z * 0.38 + map.id) < -0.45) continue
    const scale = 0.68 + random() * 0.63
    const rock = random() < 0.5 ? 'PMRocks09' : 'PMBoulders'
    if (scatter(rock, x, z, scale, 0.38 * scale, random() * 6.28, false, scale * 4)) {
      scatter('PMRocks06', x + 0.55, z - 0.27, 0.81, 0.2, random() * 6.28, false, 1.3)
      scatter(bush, x - 0.45, z + 0.48, 0.81, 0.21, random() * 6.28, true)
    }
  }

  // Make organic, asymmetric groups. Keep the entrance, foundations and lanes
  // clear even when a mission changes the ground plan underneath us.
  for (let i = 0; i < 115; i++) {
    const x = random() * 44 - 6,
      z = random() * 25 - 3.5
    const outside = x < 5 || x > 27 || z < 3 || z > 15
    if (!outside && random() < 0.64) continue
    const grove = outside || random() < 0.52
    const n = grove ? 3 + Math.floor(random() * 4) : 2
    for (let j = 0; j < n; j++) {
      const a = random() * Math.PI * 2,
        r = random() * 1.8
      const treeHere = grove && j < n / 2
      const key = treeHere ? (random() < 0.5 ? tree : tree2) : bush
      const size = treeHere ? 0.61 + random() * 0.35 : 0.65 + random() * 0.7
      scatter(key, x + Math.cos(a) * r, z + Math.sin(a) * r, size, treeHere ? 0.7 : 0.27, a, true)
    }
  }
  return props
}

export function battlefield(
  world: WireWorld,
  map: Battlefield,
  origin: Point,
  scale: number,
  sites: Site[],
  landmarks: Point[],
): WireWorld {
  const ground: Ground = ([x, z]) => [origin[0] + x * scale, origin[1] + z * scale]
  return {
    ...world,
    // Dark Mountain's light grass/sand overlay has a transparent alpha channel.
    // Use the opaque retail sand of the same set for this terrain layer.
    textureClasses: world.textureClasses.map((tile) =>
      tile.resolvedTexture?.toLowerCase() === 'tmsand04e.tga'
        ? { ...tile, resolvedTexture: 'tmsand04a.tga' }
        : tile,
    ),
    roadSegments: roads(map, ground, scale, world.isSnow),
    props: scenery(landmarks, sites, map, ground, scale, world.isSnow),
    bridgeSegments: [],
    authoredScorches: [],
  }
}
