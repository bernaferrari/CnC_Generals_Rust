// Lay the authored convoy routes onto the skirmish's real height field.
// RoadAndBridgeRenderer clips each W3D road strip to the underlying triangles.
import type {
  WireRoadSegment,
  WireWorld,
  WireWorldProp,
} from '../../../GeneralsThree/src/protocol/types'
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
    // Lead the track up to the tunnel from off the left of the board.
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
        width: scale * 1.72,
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

function scenery(map: Battlefield, ground: Ground, scale: number, snow: boolean) {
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
  const occupied: [number, number, number][] = map.pads.map(([x, z]) => [x, z, 1.47])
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
  ) {
    if (occupied.some(([a, b, r]) => Math.hypot(x - a, z - b) < r + radius)) return false
    if (
      map.roads.some(
        (lane) =>
          clearance([x, z], lane) < 0.91 + radius || (x < 1.5 && Math.abs(z - lane[0][1]) < 1 + radius),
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
      position: [east, 0, south],
      orientation: angle,
      scale: (size * scale) / 25,
      isTree: foliage,
    })
    return true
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
    const landmark = ['ZBODerrick', town, town, 'PMTOWER2', town, 'ZBODerrick'][i]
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

  // Make organic, asymmetric groups. Keep the entrance, sockets and lanes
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
    props: scenery(map, ground, scale, world.isSnow),
    bridgeSegments: [],
    authoredScorches: [],
  }
}
