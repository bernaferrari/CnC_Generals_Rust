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
  minFrameMs: number;
  maxFrameMs: number;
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
    this.benchTarget = Math.max(10, targetFrames);
    this.benchSamples = [];
    return new Promise<BenchmarkReport>((resolve) => {
      this.benchResolve = resolve;
    });
  }

  record(
    frameMs: number,
    meta: {
      backend: string;
      mode: string;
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
      this.benchSamples.push(clamped);
      if (this.benchSamples.length >= this.benchTarget) {
        const sorted = [...this.benchSamples].sort((a, b) => a - b);
        const avg = sorted.reduce((acc, v) => acc + v, 0) / Math.max(1, sorted.length);
        const report: BenchmarkReport = {
          schema: 'generals.render_benchmark.v1',
          timestampIso: new Date().toISOString(),
          targetFrames: this.benchTarget,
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
