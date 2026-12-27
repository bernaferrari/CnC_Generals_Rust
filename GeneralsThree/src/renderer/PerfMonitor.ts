// Rolling frame-time percentile monitor and deterministic benchmark runner
// producing JSON-serializable reports comparing WebGL 2 / WebGPU render costs.

export interface PerfSummary {
  backend: string;
  mode: string;
  samples: number;
  fps: number;
  avgFrameMs: number;
  p50FrameMs: number;
  p95FrameMs: number;
  p99FrameMs: number;
  drawCalls: number;
  triangles: number;
  entities: number;
  geometries: number;
  textures: number;
}

export interface BenchmarkReport extends PerfSummary {
  schema: 'generals.render_benchmark.v1';
  timestampIso: string;
  targetFrames: number;
  quality?: string;
  width?: number;
  height?: number;
  settingsChanged: boolean;
  firstDraws: { tick: number; elapsedMs: number }[];
  minFrameMs: number;
  maxFrameMs: number;
  /** Time between first presentations of successive simulation states.
   * A paused replay has no intervals and one presented tick. */
  presentation: {
    ticks: number;
    skippedTicks: number;
    rewinds: number;
    p95IntervalMs: number | null;
    averageDrawCalls: number;
  };
}

function percentile(sorted: number[], p: number): number {
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[idx];
}

export class PerfMonitor {
  private readonly capacity: number;
  private readonly frameTimes: number[] = [];
  private benchTarget = 0;
  private benchSamples: number[] = [];
  private tickIntervals: number[] = [];
  private previousTick?: number;
  private elapsed = 0;
  private firstDraws: BenchmarkReport['firstDraws'] = [];
  private settings?: string;
  private changed = false;
  private duration = 0;
  private pending?: Promise<BenchmarkReport>;
  private ticks = 0;
  private skipped = 0;
  private rewinds = 0;
  private calls = 0;
  private benchResolve: ((report: BenchmarkReport) => void) | null = null;
  lastReport: BenchmarkReport | null = null;

  constructor(capacity = 180) {
    this.capacity = Math.max(10, capacity);
  }

  get isBenchmarking(): boolean {
    return this.benchResolve !== null;
  }

  get benchmarkProgress(): { done: number; total: number } {
    return { done: this.benchSamples.length, total: this.benchTarget };
  }

  startBenchmark(targetFrames = 180): Promise<BenchmarkReport> {
    if (this.benchResolve && this.pending) return this.pending;
    this.firstDraws = [];
    this.settings = undefined;
    this.changed = false;
    this.duration = 0;
    this.previousTick = undefined;
    this.elapsed = this.ticks = this.skipped = this.rewinds = this.calls = 0;
    this.tickIntervals = [];
    this.benchTarget = Number.isFinite(targetFrames) ? Math.max(10, Math.round(targetFrames)) : 180;
    this.benchSamples = [];
    return this.pending = new Promise<BenchmarkReport>((resolve) => {
      this.benchResolve = resolve;
    });
  }

  record(
    frameMs: number,
    meta: {
      backend: string;
      mode: string;
      tick?: number;
      quality?: string;
      width?: number;
      height?: number;
      drawCalls: number;
      triangles: number;
      entities: number;
      geometries: number;
      textures: number;
    },
  ): PerfSummary {
    const clamped = Math.max(0, Number.isFinite(frameMs) ? frameMs : 0);
    this.frameTimes.push(clamped);
    if (this.frameTimes.length > this.capacity) {
      this.frameTimes.shift();
    }

    if (this.benchResolve) {
      const key = [meta.backend, meta.mode, meta.quality, meta.width, meta.height].join('/');
      this.settings ??= key;
      this.changed ||= key !== this.settings;
      if (this.benchSamples.length) this.duration += clamped;
      this.calls += meta.drawCalls;
      this.elapsed += clamped;
      if (meta.tick !== undefined && meta.tick !== this.previousTick) {
        if (this.previousTick !== undefined) {
          if (meta.tick < this.previousTick) this.rewinds++;
          else {
            this.tickIntervals.push(this.elapsed);
            this.skipped += meta.tick - this.previousTick - 1;
          }
        }
        this.firstDraws.push({ tick: meta.tick, elapsedMs: Number(this.duration.toFixed(2)) });
        this.previousTick = meta.tick;
        this.ticks++;
        this.elapsed = 0;
      }
      this.benchSamples.push(clamped);
      if (this.benchSamples.length >= this.benchTarget) {
        const sorted = [...this.benchSamples].sort((a, b) => a - b);
        const avg = sorted.reduce((acc, v) => acc + v, 0) / Math.max(1, sorted.length);
        const report: BenchmarkReport = {
          schema: 'generals.render_benchmark.v1',
          timestampIso: new Date().toISOString(),
          targetFrames: this.benchTarget,
          quality: meta.quality, width: meta.width, height: meta.height,
          settingsChanged: this.changed,
          firstDraws: this.firstDraws,
          presentation: {
            ticks: this.ticks,
            skippedTicks: this.skipped,
            rewinds: this.rewinds,
            p95IntervalMs: this.tickIntervals.length
              ? Number(percentile(this.tickIntervals.sort((a, b) => a - b), 95).toFixed(2)) : null,
            averageDrawCalls: Number((this.calls / sorted.length).toFixed(2)),
          },
          backend: meta.backend,
          mode: meta.mode,
          samples: sorted.length,
          fps: avg > 0.001 ? Math.round(1000 / avg) : 0,
          avgFrameMs: Number(avg.toFixed(2)),
          p50FrameMs: Number(percentile(sorted, 50).toFixed(2)),
          p95FrameMs: Number(percentile(sorted, 95).toFixed(2)),
          p99FrameMs: Number(percentile(sorted, 99).toFixed(2)),
          minFrameMs: Number((sorted[0] ?? 0).toFixed(2)),
          maxFrameMs: Number((sorted[sorted.length - 1] ?? 0).toFixed(2)),
          drawCalls: meta.drawCalls,
          triangles: meta.triangles,
          entities: meta.entities,
          geometries: meta.geometries,
          textures: meta.textures,
        };
        this.lastReport = report;
        const resolve = this.benchResolve;
        this.benchResolve = null;
        this.pending = undefined;
        this.benchSamples = [];
        resolve(report);
      }
    }

    const sorted = [...this.frameTimes].sort((a, b) => a - b);
    const avg = sorted.reduce((acc, v) => acc + v, 0) / Math.max(1, sorted.length);
    return {
      backend: meta.backend,
      mode: meta.mode,
      samples: sorted.length,
      fps: avg > 0.001 ? Math.round(1000 / avg) : 0,
      avgFrameMs: Number(avg.toFixed(2)),
      p50FrameMs: Number(percentile(sorted, 50).toFixed(2)),
      p95FrameMs: Number(percentile(sorted, 95).toFixed(2)),
      p99FrameMs: Number(percentile(sorted, 99).toFixed(2)),
      drawCalls: meta.drawCalls,
      triangles: meta.triangles,
      entities: meta.entities,
      geometries: meta.geometries,
      textures: meta.textures,
    };
  }
}
