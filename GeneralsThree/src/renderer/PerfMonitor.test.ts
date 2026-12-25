import { expect, it } from 'vitest';
import { PerfMonitor } from './PerfMonitor.ts';

it('distinguishes new simulation ticks from redraws, missed ticks and rewinds', async () => {
  const monitor = new PerfMonitor();
  const result = monitor.startBenchmark(10);
  for (const tick of [20, 20, 20, 21, 21, 23, 23, 12, 12, 12]) {
    monitor.record(10, { backend: 'WebGL 2', mode: 'battle', tick, drawCalls: 42,
      triangles: 1, entities: 1, geometries: 1, textures: 1 });
  }
  expect((await result).presentation).toEqual({
    ticks: 4, skippedTicks: 1, rewinds: 1, p95IntervalMs: 30, averageDrawCalls: 42,
  });
});
