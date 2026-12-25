import type { Vector3 } from 'three';
import type { WireDamageField, WireFrame, WireNuclearBurst } from './types.ts';

export const EFFECTS = ['nuke', 'missile', 'explosion', 'toxin', 'radiation'] as const;
export type PreviewKind = typeof EFFECTS[number];
type Point = [number, number, number];

// Match neutron_front in Sim/special_power_strikes/neutron_slow_death.rs.
// Delays are fractional logic frames, including the last wave at 930 ms.
const waves = [[3, 60], [6, 90], [9.9, 120], [15, 150], [21, 180], [27.9, 210]] as const;
function neutronFront(age: number): Pick<WireNuclearBurst, 'frontRadius' | 'frontStrength'> {
  let start = 0, radius = 0;
  for (const [end, outer] of waves) {
    if (age <= end) {
      return { frontRadius: radius + (outer - radius) * (age - start) / (end - start), frontStrength: 1 };
    }
    start = end;
    radius = outer;
  }
  const t = Math.min(1, (age - start) / 24);
  return { frontRadius: radius + 4.6 * (age - start), frontStrength: 1 - t * t * (3 - 2 * t) };
}

/** An offline 30 Hz recording. Share one still copy of the map's actors across
 * ticks, with no inherited shots, camera cuts or selections from the source. */
export function combatPreview(kind: PreviewKind, base: WireFrame, target: Vector3,
    height: (x: number, z: number) => number): WireFrame[] {
  const objects = base.objects.map(o => ({
    ...o, selected: false, selectionFlashRemaining: 0, moving: false, attacking: false,
    isFiringWeapon: false, moveDestination: null, velocity: [0, 0, 0] as Point,
  }));
  const frames = Array.from({ length: 361 }, (_, frame): WireFrame => ({
    frame, timeSeconds: frame / 30, worldRevision: base.worldRevision, objects,
    localPlayerId: base.localPlayerId, hud: base.hud, simPaused: false, simSpeed: 1,
    fowShellBypass: true, fowRevision: 0, windXz: [3.2, -1.4],
    cameraCommands: {
      focus: null, zoom: null, pitch: null, rotate: null, shakers: [], bwMode: null,
      fadeType: 0, fadeIntensity: 0, fadeDiffuse: 0,
    },
    projectiles: [], particleSystems: [], laserBeams: [], sceneLines: [], projectileStreams: [],
    floatingTexts: [], events: [], dynamicLights: [], nuclearBursts: [], groundBlasts: [], damageFields: [],
  }));
  const at = (dx = 0, dz = 0): Point => {
    const x = target.x + dx, z = target.z + dz;
    return [x, height(x, z), z];
  };
  const field = (f: WireDamageField) => {
    for (let tick = f.spawnFrame; tick < Math.min(frames.length, f.expiresFrame); tick++) {
      frames[tick].damageFields!.push(f);
    }
  };
  const blast = (id: number, spawnFrame: number, center: Point, radius: number) => {
    // Bridge impact snapshots survive a few skipped network packets.
    for (let tick = spawnFrame; tick < spawnFrame + 12; tick++) {
      frames[tick].groundBlasts!.push({ id, spawnFrame, center, radius });
    }
  };
  const emitter = (id: number, spawnedFrame: number, position: Point, templateName: string) => {
    frames[spawnedFrame].particleSystems.push({
      id, spawnedFrame, position, templateName, kind: 'Explosion', active: true, fxListName: '',
    });
  };

  // An analytic arc gives the body its tangent and the replay its trail even
  // when seeking straight to impact. Speeds are in world units per second.
  const fly = (id: number, launch: number, duration: number, from: Point, end: Point, lift: number, name: string) => {
    const dx = end[0] - from[0], dy = end[1] - from[1], dz = end[2] - from[2];
    const rate = 30 / duration;
    for (let i = 0; i < duration; i++) {
      const t = i / duration;
      frames[launch + i].projectiles.push({
        id, modelKey: '', projectileObjectName: name, exhaustName: 'MissileExhaust',
        isHoming: true, modelHidden: false, targetPosition: end,
        position: [from[0] + t * dx, from[1] + t * dy + 4 * lift * t * (1 - t), from[2] + t * dz],
        velocity: [rate * dx, rate * (dy + 4 * lift * (1 - 2 * t)), rate * dz],
      });
    }
  };

  if (kind === 'nuke') {
    const center = at(), impact = 45, lifetimeTicks = 105;
    fly(100, 0, impact, [center[0] - 36, center[1] + 248, center[2] - 32], center, 16, 'NeutronMissile');
    for (let elapsedTicks = 0; elapsedTicks < lifetimeTicks; elapsedTicks++) {
      frames[impact + elapsedTicks].nuclearBursts!.push({
        id: 100, center, elapsedTicks, lifetimeTicks, ...neutronFront(elapsedTicks),
      });
    }
    const spawnFrame = impact + 53;
    field({ id: 101, kind: 'radiation', center, radius: 200, spawnFrame, expiresFrame: spawnFrame + 900 });
  } else if (kind === 'missile') {
    // Give the staggered salvo separate lanes, then converge on the target.
    const shots = [
      [0, 89, -124, 98, -57, -26], [13, 92, -77, 123, 15, -59],
      [30, 85, -2, 78, -20, 27], [48, 98, -108, 110, 68, -8],
      [64, 94, 16, 88, 28, 53], [89, 96, -57, 134, 0, 0],
    ];
    for (const [i, [start, duration, lane, lift, dx, dz]] of shots.entries()) {
      const from = at(-318 + i * 4, lane), end = at(dx, dz);
      from[1] += 24;
      fly(200 + i, start, duration, from, end, lift, i === 5 ? 'ScudMissile' : 'TomahawkMissile');
      blast(210 + i, start + duration, end, i === 5 ? 69 : 40);
    }
  } else if (kind === 'explosion') {
    blast(300, 6, at(-103, 15), 32);
    blast(301, 15, at(-69, -25), 53);
    emitter(302, 33, at(-32, 21), 'NapalmExplosion');
    blast(303, 52, at(), 99);
    blast(304, 65, at(45, -44), 46);
    emitter(305, 80, at(57, 28), 'NapalmExplosion');
    blast(306, 101, at(101, 2), 54);
  } else if (kind === 'toxin') {
    for (const [i, toxinTier] of ([undefined, 'anthrax', 'gamma'] as const).entries()) {
      const center = at((i - 1) * 99, i === 1 ? -32 : 14);
      const spawnFrame = 5 + i * 23;
      blast(400 + i, spawnFrame, center, 24);
      field({ id: 410 + i, kind: 'toxin', toxinTier, center, spawnFrame, radius: 65, expiresFrame: 345 + i * 22 });
    }
  } else {
    emitter(500, 9, at(), 'NukeCannonExplosion');
    field({ id: 501, kind: 'radiation', center: at(), spawnFrame: 18, radius: 109, expiresFrame: 918 });
  }
  return frames;
}
