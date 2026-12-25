import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CombatHistory } from '../renderer/vfx/CombatHistory.ts';
import { combatPreview, EFFECTS, type PreviewKind } from './CombatPreview.ts';
import { OfflineDemoProvider } from './OfflineDemoProvider.ts';

const base = new OfflineDemoProvider().nextFrame();
const height = (x: number, z: number) => x * .04 - z * .03 + 12;
const target = new Vector3(360, height(360, 505), 505);
const recording = (kind: PreviewKind) => combatPreview(kind, base, target, height);

describe('offline combat preview', () => {
  it.each(EFFECTS)('isolates the %s recording from the captured game and its camera', kind => {
    const original = structuredClone(base);
    const frames = recording(kind);
    expect(frames.length).toBeGreaterThanOrEqual(361);
    expect(frames.every((f, i) => f.frame === i && f.timeSeconds === i / 30 &&
      f.fowShellBypass && !f.fowGrid && !f.events.length &&
      f.cameraCommands.fadeType === 0 && !f.laserBeams.length)).toBe(true);
    expect(frames[0].objects.some(o => o.selected || o.moving || o.isFiringWeapon)).toBe(false);
    expect(base).toEqual(original);
  });

  it('reconstructs a single strategic detonation across seeks and follows the Rust front and fallout', () => {
    const frames = recording('nuke');
    const history = new CombatHistory();
    history.reset(frames);
    history.sample(frames[220]);
    expect(history.strikes).toMatchObject([{ start: 45, kind: 'nuclear', position: target }]);
    history.sample(frames[44]);
    expect(history.strikes).toHaveLength(0);
    expect(history.trails.get(100)).toHaveLength(45);
    expect(frames[44].projectiles[0].velocity[1]).toBeLessThan(0);
    expect(frames[45].projectiles).toHaveLength(0);
    expect(frames[48].nuclearBursts![0]).toMatchObject({ frontRadius: 60, frontStrength: 1 });
    expect(frames[73].nuclearBursts![0].frontRadius).toBeCloseTo(210.46);
    expect(frames[97].nuclearBursts![0].frontStrength).toBe(0);
    expect(frames[97].damageFields).toHaveLength(0);
    expect(frames[98].damageFields).toMatchObject([{ kind: 'radiation', radius: 200 }]);
    expect(frames[360].damageFields).toHaveLength(1);
  });

  it('gives each projectile a continuous ascending and descending path to exactly one impact', () => {
    const frames = recording('missile');
    const history = new CombatHistory();
    history.reset(frames);
    history.sample(frames[200]);
    expect(history.strikes).toHaveLength(6);
    expect(frames[1534].damageFields).toMatchObject([{ kind: 'toxin', radius: 140 }]);
    expect(frames[1535].damageFields).toHaveLength(0);
    for (const s of history.strikes) {
      const flight = frames.flatMap(f => f.projectiles).filter(p => s.position.equals(new Vector3(...p.targetPosition)));
      expect(flight.length).toBeGreaterThanOrEqual(85);
      expect(flight[0].velocity[1]).toBeGreaterThan(0);
      expect(flight.at(-1)!.velocity[1]).toBeLessThan(0);
      expect(s.position.y).toBeCloseTo(height(s.position.x, s.position.z));
      expect(frames[s.start - 1].projectiles).toContain(flight.at(-1));
      expect(frames[s.start].projectiles.some(p => p.id === flight[0].id)).toBe(false);
    }
  });

  it('separates chain explosions, tactical radiation and all three toxin variants', () => {
    const history = new CombatHistory();
    const chain = recording('explosion');
    history.reset(chain);
    history.sample(chain[140]);
    expect(history.strikes.map(s => s.kind)).toEqual(['blast', 'blast', 'napalm', 'fuel', 'blast', 'napalm', 'blast']);
    const radiation = recording('radiation');
    history.reset(radiation);
    history.sample(radiation[140]);
    expect(history.strikes).toMatchObject([{ kind: 'atomic' }]);
    expect(radiation[140].damageFields).toMatchObject([{ kind: 'radiation' }]);
    expect(recording('toxin')[140].damageFields!.map(f => f.toxinTier ?? f.kind)).toEqual(['toxin', 'anthrax', 'gamma']);
  });
});
