// Frame pose interpolation ported from `GeneralsRust/Code/Main/src/presentation_frame/interpolation.rs`
// plus HTTP/WebSocket bridge client with deduplicated asset loading.

import type { LoadedScenePack } from './PackLoader.ts';
import type {
  ClientCommand,
  ServerMessage,
  WireFrame,
  WireObject,
  WireW3DModel,
  WireWorld,
} from './types.ts';

export const DEFAULT_SIM_DT = 1 / 30;
export const DEFAULT_TELEPORT_THRESHOLD_SQ = 120 * 120;

export function wrapAnglePi(angle: number): number {
  let a = (angle + Math.PI) % (Math.PI * 2);
  if (a < 0) a += Math.PI * 2;
  return a - Math.PI;
}

export function lerpAngleShortest(a: number, b: number, t: number): number {
  const delta = wrapAnglePi(b - a);
  return a + delta * t;
}

export function clampAlpha(alpha: number): number {
  if (!Number.isFinite(alpha)) return 1;
  return Math.max(0, Math.min(1, alpha));
}

export interface PoseSample {
  position: [number, number, number];
  orientation: number;
  turretAngleDeg: number;
  turretPitchDeg: number;
}

export interface InterpolatedPose {
  x: number;
  y: number;
  z: number;
  orientation: number;
  turretAngleDeg: number;
  turretPitchDeg: number;
}

/** Live ticks wrap at u32::MAX. Same-tick HUD updates are valid even while paused.
 * Replay seeks deliberately bypass this ordering rule. */
export function isOlderLiveTick(incoming: number, current: number): boolean {
  return ((incoming - current) | 0) < 0;
}

/** During a map fetch the stream may overtake the HTTP snapshot. Carry sparse
 * shroud data only for the exact world and visibility revision that own it. */
export function mergeLiveFrame(base: WireFrame, update: WireFrame): WireFrame {
  if (base.worldRevision !== update.worldRevision || isOlderLiveTick(update.frame, base.frame)) return base;
  if (!update.fowGrid && base.fowGrid && update.fowRevision === base.fowRevision) {
    return { ...update, fowGrid: base.fowGrid };
  }
  return update;
}

export class FrameInterpolator {
  private prev = new Map<number, PoseSample>();
  private curr = new Map<number, PoseSample>();
  private lastTickTimeMs = 0;
  private lastArrivalMs: number | null = null;
  private paused = false;
  private displayedAlpha = 0;
  private tickIntervalMs = 1000 / 30;
  private lastFrameNumber = -1;
  private replayFrame = -1;

  reset(): void {
    this.prev.clear();
    this.curr.clear();
    this.lastFrameNumber = -1;
    this.replayFrame = -1;
    this.tickIntervalMs = 1000 / 30;
    this.lastArrivalMs = null;
    this.paused = false;
    this.displayedAlpha = 0;
    this.lastTickTimeMs = 0;
  }

  /** The pack already knows both poses. Never blend from the previous seek. */
  setReplayPair(current: WireFrame, next?: WireFrame): void {
    if (this.replayFrame === current.frame) return;
    if (this.lastFrameNumber !== current.frame) {
      this.reset();
      this.capture(current);
    }
    if (next) {
      this.prev = this.curr;
      this.capture(next);
    }
    this.replayFrame = current.frame;
  }

  pushFrame(frame: WireFrame, nowMs = performance.now()): void {
    if (frame.frame === this.lastFrameNumber) {
      // A pause or HUD update can arrive between draws. Freeze the fraction
      // actually shown, then exclude the wait from both clocks on resume.
      if (this.paused !== frame.simPaused) {
        this.lastArrivalMs = null;
        this.lastTickTimeMs = nowMs - this.displayedAlpha * Math.max(16, this.tickIntervalMs);
        this.paused = frame.simPaused;
      }
      this.capture(frame);
      return;
    }
    if (this.lastArrivalMs !== null && !frame.simPaused) {
      const elapsed = nowMs - this.lastArrivalMs;
      if (elapsed > 8 && elapsed < 250) {
        this.tickIntervalMs = this.tickIntervalMs * 0.7 + elapsed * 0.3;
      }
    }
    this.paused = frame.simPaused;
    this.lastArrivalMs = this.paused ? null : nowMs;
    this.lastTickTimeMs = nowMs;
    this.displayedAlpha = 0;
    // A manual step has already reached its destination. Holding alpha at
    // zero must show the new pose, including on a same-tick resume.
    if (this.paused) this.prev.clear();
    else this.prev = this.curr;
    this.capture(frame);
  }

  private capture(frame: WireFrame): void {
    this.lastFrameNumber = frame.frame;
    const next = new Map<number, PoseSample>();
    for (const obj of frame.objects) {
      next.set(obj.id, {
        position: [obj.position[0], obj.position[1], obj.position[2]],
        orientation: obj.orientation,
        turretAngleDeg: obj.turretAngleDeg,
        turretPitchDeg: obj.turretPitchDeg,
      });
    }
    this.curr = next;
  }

  alpha(nowMs = performance.now()): number {
    if (!this.paused) {
      const elapsed = (nowMs - this.lastTickTimeMs) / Math.max(16, this.tickIntervalMs);
      this.displayedAlpha = Math.max(this.displayedAlpha, clampAlpha(elapsed));
    }
    return this.displayedAlpha;
  }

  sample(obj: WireObject, alpha: number): InterpolatedPose {
    const p = this.prev.get(obj.id);
    const c = this.curr.get(obj.id);
    const targetX = obj.position[0];
    const targetY = obj.position[1];
    const targetZ = obj.position[2];

    if (!p || !c) {
      return {
        x: targetX,
        y: targetY,
        z: targetZ,
        orientation: obj.orientation,
        turretAngleDeg: obj.turretAngleDeg,
        turretPitchDeg: obj.turretPitchDeg,
      };
    }

    const dx = c.position[0] - p.position[0];
    const dy = c.position[1] - p.position[1];
    const dz = c.position[2] - p.position[2];
    if (dx * dx + dy * dy + dz * dz > DEFAULT_TELEPORT_THRESHOLD_SQ) {
      return {
        x: c.position[0],
        y: c.position[1],
        z: c.position[2],
        orientation: c.orientation,
        turretAngleDeg: c.turretAngleDeg,
        turretPitchDeg: c.turretPitchDeg,
      };
    }

    const t = clampAlpha(alpha);
    return {
      x: p.position[0] + dx * t,
      y: p.position[1] + dy * t,
      z: p.position[2] + dz * t,
      orientation: lerpAngleShortest(p.orientation, c.orientation, t),
      turretAngleDeg: p.turretAngleDeg + (c.turretAngleDeg - p.turretAngleDeg) * t,
      turretPitchDeg: p.turretPitchDeg + (c.turretPitchDeg - p.turretPitchDeg) * t,
    };
  }
}

export interface EngineClientCallbacks {
  onFrame: (frame: WireFrame) => void;
  onWorldChanged: (revision: number, mapPath: string) => void;
  onConnectionChange: (connected: boolean) => void;
  onMessage?: (msg: string, level: 'info' | 'warn') => void;
}

export class EngineClient {
  private ws: WebSocket | null = null;
  private reconnectTimer: number | null = null;
  private disposed = false;
  private inflightModels = new Map<string, Promise<WireW3DModel | null>>();
  private modelDataCache = new Map<string, WireW3DModel | null>();
  private pack: LoadedScenePack | null = null;
  private callbacks: EngineClientCallbacks;

  constructor(callbacks: EngineClientCallbacks) {
    this.callbacks = callbacks;
  }

  get activePack(): LoadedScenePack | null {
    return this.pack;
  }

  setActivePack(pack: LoadedScenePack | null): void {
    if (this.pack && this.pack !== pack) {
      this.pack.dispose();
    }
    this.pack = pack;
    this.modelDataCache.clear();
    this.inflightModels.clear();
  }

  async probe(): Promise<boolean> {
    const controller = new AbortController();
    const timeout = window.setTimeout(() => controller.abort(), 1600);
    try {
      const resp = await fetch('/api/status', { signal: controller.signal, cache: 'no-store' });
      // Static hosts may serve index.html with status 200 for unknown routes.
      return resp.ok && (await resp.json()).ok === true;
    } catch {
      return false;
    } finally {
      window.clearTimeout(timeout);
    }
  }

  async fetchWorld(): Promise<WireWorld> {
    const resp = await fetch('/api/world');
    if (!resp.ok) throw new Error(`Failed to fetch world: HTTP ${resp.status}`);
    return (await resp.json()) as WireWorld;
  }

  async fetchFrame(): Promise<WireFrame> {
    const resp = await fetch('/api/frame');
    if (!resp.ok) throw new Error(`Failed to fetch frame: HTTP ${resp.status}`);
    return (await resp.json()) as WireFrame;
  }

  async fetchMaps(): Promise<string[]> {
    const resp = await fetch('/api/maps');
    if (!resp.ok) return [];
    return (await resp.json()) as string[];
  }

  async fetchModelList(query = '', limit = 250): Promise<string[]> {
    if (this.pack) {
      return this.pack.listModels(query, limit);
    }
    const params = new URLSearchParams({ q: query, limit: String(limit) });
    const resp = await fetch(`/api/models?${params.toString()}`);
    if (!resp.ok) return [];
    return (await resp.json()) as string[];
  }

  async fetchModel(name: string): Promise<WireW3DModel | null> {
    if (this.pack) {
      return this.pack.getModel(name);
    }
    const key = name.trim().toLowerCase();
    if (!key) return null;
    if (this.modelDataCache.has(key)) {
      return this.modelDataCache.get(key) ?? null;
    }
    const existing = this.inflightModels.get(key);
    if (existing) return existing;

    const task = (async () => {
      try {
        const resp = await fetch(`/api/model/${encodeURIComponent(name.trim())}`, {
          cache: 'no-store',
        });
        if (!resp.ok) {
          this.modelDataCache.set(key, null);
          return null;
        }
        const data = (await resp.json()) as WireW3DModel;
        this.modelDataCache.set(key, data);
        return data;
      } catch {
        this.modelDataCache.set(key, null);
        return null;
      } finally {
        this.inflightModels.delete(key);
      }
    })();

    this.inflightModels.set(key, task);
    return task;
  }

  compressedUrl(name: string): string {
    if (this.pack) return this.pack.compressedUrl?.(name) ?? '';
    return import.meta.env.DEV ? this.textureUrl(name.toLowerCase()) + '?gpu=1' : '';
  }

  textureUrl(name: string): string {
    if (this.pack) {
      return this.pack.getTextureUrl(name);
    }
    return `/api/texture/${encodeURIComponent(name.trim())}`;
  }

  connectWs(): void {
    if (this.disposed) return;
    if (this.ws && (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)) {
      return;
    }
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const url = `${proto}//${window.location.host}/ws`;
    const ws = new WebSocket(url);
    this.ws = ws;

    ws.onopen = () => {
      if (ws !== this.ws) return;
      this.callbacks.onConnectionChange(true);
    };

    ws.onmessage = (ev) => {
      if (ws !== this.ws) return;
      if (typeof ev.data !== 'string') return;
      try {
        const msg = JSON.parse(ev.data) as ServerMessage;
        if (msg.kind === 'frame') {
          this.callbacks.onFrame(msg.data);
        } else if (msg.kind === 'worldChanged') {
          this.callbacks.onWorldChanged(msg.worldRevision, msg.mapPath);
        } else if (msg.kind === 'error') {
          this.callbacks.onMessage?.(msg.message, 'warn');
        }
      } catch {
        // Ignore malformed packets
      }
    };

    ws.onclose = () => {
      if (ws !== this.ws) return;
      this.ws = null;
      this.callbacks.onConnectionChange(false);
      if (!this.disposed) {
        this.reconnectTimer = window.setTimeout(() => this.connectWs(), 2000);
      }
    };

    ws.onerror = () => {
      ws.close();
    };
  }

  sendCommand(cmd: ClientCommand): void {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(cmd));
      return;
    }
    void fetch('/api/command', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(cmd),
    }).catch(() => {});
  }

  dispose(): void {
    this.disposed = true;
    if (this.reconnectTimer !== null) {
      window.clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    if (this.ws) {
      this.ws.close();
      this.ws = null;
    }
  }
}
