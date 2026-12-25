import type { WireNuclearBurst } from './types.ts';

// Sim/special_power_strikes/neutron_slow_death.rs. Keep the fractional
// delays here, since rounding them moves the boundary between two ticks.
const waves = [[3, 60], [6, 90], [9.9, 120], [15, 150], [21, 180], [27.9, 210]] as const;
export const NEUTRON_REACH = 210;

export function neutronFront(age: number): Pick<WireNuclearBurst, 'frontRadius' | 'frontStrength'> {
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

// The visible front coasts past the final damage wave. Only the expanding
// shell up to 210 can hit an object, once, starting on the first logic tick.
export function neutronHitTick(horizontalDistance: number): number {
  let start = 0, radius = 0;
  for (const [end, outer] of waves) {
    if (horizontalDistance <= outer) {
      return Math.max(1, Math.ceil(start + (end - start) * (horizontalDistance - radius) / (outer - radius)));
    }
    start = end;
    radius = outer;
  }
  return Infinity;
}

export function neutronDamage(distance3d: number): number {
  return Math.max(300, 3500 * (1 - Math.max(0, distance3d - 60) / 150.01));
}
