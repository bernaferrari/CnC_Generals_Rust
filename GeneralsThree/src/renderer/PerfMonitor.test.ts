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

it('shares an active run and flags resolution changes while timing first draws', async () => {
  const monitor = new PerfMonitor();
  const run = monitor.startBenchmark(10);
  expect(monitor.startBenchmark(180)).toBe(run);
  for (let i = 0; i < 10; i++) {
    monitor.record(i ? 10 : 83, { backend: 'WebGPU', mode: 'battle', quality: 'high',
      width: i < 5 ? 1920 : 1280, height: 1080, tick: i < 2 ? 40 : 41,
      drawCalls: 1, triangles: 1, entities: 1, geometries: 1, textures: 1 });
  }
  expect(await run).toMatchObject({
    settingsChanged: true, quality: 'high', width: 1280, height: 1080,
    firstDraws: [{ tick: 40, elapsedMs: 0 }, { tick: 41, elapsedMs: 20 }],
  });
  expect(monitor.isBenchmarking).toBe(false);
});
