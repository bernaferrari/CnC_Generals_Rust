import type { WireWorldProp } from '../../protocol/types.ts';
import type { PropDamage } from './PropDestruction.ts';

export interface FallenProp extends Omit<PropDamage, 'age'> { tick: number }
const CELL = 40;
const key = (x: number, z: number) => `${x},${z}`;

/** Static W3D scenery has no body in GameLogic. Only test nearby trees
 * against the swept trunk. Schedule collisions in logic ticks so seeking
 * or skipping a rendered frame cannot change the outcome. */
export class TreeFall {
  private readonly grid = new Map<string, number[]>();

  constructor(private readonly props: readonly WireWorldProp[]) {
    props.forEach((p, i) => {
      if (!p.isTree) return;
      const id = key(Math.floor(p.position[0] / CELL), Math.floor(p.position[2] / CELL));
      let trees = this.grid.get(id);
      if (!trees) this.grid.set(id, trees = []);
      trees.push(i);
    });
  }

  propagate(fallen: Map<number, FallenProp>, front: FallenProp[], wind: readonly number[]): void {
    const speed = Math.hypot(wind[0], wind[1]) || 1;
    for (let depth = 0; depth < 4 && front.length; depth++) {
      const next: FallenProp[] = [];
      for (const source of front) {
        if (fallen.get(source.index) !== source) continue;
        const p = this.props[source.index];
        const [x, y, z] = p.position;
        const [fx, fz] = source.direction;
        const brush = /bush|shrub|grass|scrub/i.test(p.templateName + p.modelKey);
        const reach = brush ? 0 : Math.min(39, 27 * p.scale) * (1 - depth * 0.12);
        const cx = Math.floor(x / CELL), cz = Math.floor(z / CELL);
        for (let i = cx - 1; i <= cx + 1; i++) for (let j = cz - 1; j <= cz + 1; j++) {
          const trees = this.grid.get(key(i, j));
          if (!trees) continue;
          for (const index of trees) {
            const [tx, ty, tz] = this.props[index].position;
            const dx = tx - x, dz = tz - z;
            const d = Math.hypot(dx, dz);
            if (d < 0.1 || Math.abs(ty - y) > 12) continue;
            const alignment = (wind[0] * dx + wind[1] * dz) / (speed * d);
            const burning = !!source.burning && depth < 3 && d < 14 + alignment * 8;
            const hit = d <= reach && dx * fx + dz * fz > 0 && Math.abs(dx * fz - dz * fx) < 4.5;
            if (!burning && !hit) continue;
            const tick = source.tick + (hit ? 11 + Math.round(12 * d / reach) : Math.round(48 + d));
            const prior = fallen.get(index);
            if (prior && prior.tick <= tick) continue;
            const fall: FallenProp = { index, tick, kind: 'tree', direction: [dx / d, dz / d], burning };
            fallen.set(index, fall);
            next.push(fall);
          }
        }
      }
      front = next;
    }
  }
}
