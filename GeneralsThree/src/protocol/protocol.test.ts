import { describe, expect, it, vi } from 'vitest';
import {
  decodeFloat32,
  decodeInt16,
  decodeUint16,
  decodeUint8,
  encodeFloat32,
  encodeInt16,
  encodeUint8,
} from './types.ts';
import type { WireFrame } from './types.ts';
import { EngineClient, FrameInterpolator, isOlderLiveTick, mergeLiveFrame, lerpAngleShortest, wrapAnglePi } from './EngineClient.ts';
import { HOUSE_COLOR_SCALE, isHouseColorTextureName } from '../assets/TextureCache.ts';
import { OfflineDemoProvider } from './OfflineDemoProvider.ts';
import {
  createSampleFormationTrace,
  parseFrameTrace,
  sampleTraceFrame,
  TimelineController,
} from './TracePlayer.ts';
import { PerfMonitor } from '../renderer/PerfMonitor.ts';

describe('protocol binary codecs', () => {
  it('round-trips Float32Array, Int16Array, and Uint8Array', () => {
    const f = new Float32Array([0, 12.5, -42.25, 1024]);
    expect(Array.from(decodeFloat32(encodeFloat32(f)))).toEqual(Array.from(f));

    const i16 = new Int16Array([-5, 0, 123, 32767]);
    expect(Array.from(decodeInt16(encodeInt16(i16)))).toEqual(Array.from(i16));

    const u8 = new Uint8Array([0, 128, 255, 64]);
    expect(Array.from(decodeUint8(encodeUint8(u8)))).toEqual(Array.from(u8));

    const u16 = new Uint16Array([0, 1, 14, 65535]);
    const u16Bytes = new Uint8Array(u16.buffer, u16.byteOffset, u16.byteLength);
    expect(Array.from(decodeUint16(encodeUint8(u16Bytes)))).toEqual(Array.from(u16));
  });
});

describe('live frame delivery', () => {
  it('accepts paused HUD changes and counter wrap without accepting old poses', () => {
    expect(isOlderLiveTick(82, 83)).toBe(true);
    expect(isOlderLiveTick(83, 83)).toBe(false);
    expect(isOlderLiveTick(86, 83)).toBe(false);
    expect(isOlderLiveTick(0, 0xffff_ffff)).toBe(false);
    expect(isOlderLiveTick(0xffff_ffff, 0)).toBe(true);
  });

  it('keeps the newest pose and matching sparse shroud during a world fetch', () => {
    const demo = new OfflineDemoProvider();
    const base = { ...demo.nextFrame(), frame: 70, fowRevision: 3 };
    expect(base.fowGrid).toBeDefined();
    const update = { ...base, frame: 72, fowGrid: undefined };
    expect(mergeLiveFrame(base, update)).toEqual({ ...update, fowGrid: base.fowGrid });
    expect(mergeLiveFrame(base, { ...update, fowRevision: 4 }).fowGrid).toBeUndefined();
    expect(mergeLiveFrame(base, { ...update, worldRevision: 2 })).toBe(base);
    expect(mergeLiveFrame(base, { ...update, frame: 69 })).toBe(base);
  });

  it('ignores delayed packets and close events from a replaced socket', () => {
    const sockets: WebSocket[] = [];
    class Socket {
      static OPEN = 1;
      static CONNECTING = 0;
      readyState = 2;
      constructor() { sockets.push(this as unknown as WebSocket); }
      close() {}
    }
    vi.stubGlobal('WebSocket', Socket);
    vi.stubGlobal('window', { location: { protocol: 'http:', host: 'localhost' } });
    const onFrame = vi.fn();
    const onConnectionChange = vi.fn();
    const client = new EngineClient({ onFrame, onConnectionChange, onWorldChanged: vi.fn() });
    try {
      client.connectWs();
      client.connectWs();
      const [old, live] = sockets;
      const packet = (frame: number) => new MessageEvent('message', {
        data: JSON.stringify({ kind: 'frame', data: { frame } }),
      });
      live.onmessage!(packet(41));
      old.onmessage!(packet(39));
      old.onclose!({} as CloseEvent);
      live.onmessage!(packet(42));
      expect(onFrame.mock.calls.map(([f]) => f.frame)).toEqual([41, 42]);
      expect(onConnectionChange).not.toHaveBeenCalled();
    } finally {
      client.dispose();
      vi.unstubAllGlobals();
    }
  });
});

describe('frame interpolation', () => {
  it('interpolates angles across the -PI/+PI seam via shortest path', () => {
    expect(wrapAnglePi(Math.PI + 0.25)).toBeCloseTo(-Math.PI + 0.25, 5);
    const mid = lerpAngleShortest(Math.PI - 0.1, -Math.PI + 0.1, 0.5);
    expect(Math.abs(wrapAnglePi(mid - Math.PI))).toBeLessThan(0.01);
  });

  it('starts a new map at 30 Hz even after a slow stream', () => {
    const demo = new OfflineDemoProvider();
    const interp = new FrameInterpolator();
    interp.pushFrame(demo.nextFrame(), 0);
    interp.pushFrame(demo.nextFrame(), 150);
    interp.reset();
    interp.pushFrame(demo.nextFrame(), 200);
    expect(interp.alpha(200 + 1000 / 60)).toBeCloseTo(0.5);
  });

  function liveFrames() {
    const base = new OfflineDemoProvider().nextFrame();
    return (frame: number, x: number, simPaused = false): WireFrame => ({
      ...base, frame, simPaused,
      objects: [{ ...base.objects[0], position: [x, 0, 0] }],
    });
  }

  it('holds the last displayed live fraction through same-tick pauses and resumes without a catch-up jump', () => {
    const frame = liveFrames();
    const interp = new FrameInterpolator();
    const tick = 1000 / 30;
    interp.pushFrame(frame(40, 0), 0);
    const moving = frame(41, 10);
    interp.pushFrame(moving, tick);
    const drawn = interp.alpha(tick * 1.6);
    expect(drawn).toBeCloseTo(.6);
    interp.pushFrame(frame(41, 10, true), tick * 1.8);
    for (const now of [90, 350, 950]) {
      interp.pushFrame(frame(41, 10, true), now);
      expect(interp.alpha(now)).toBe(drawn);
      expect(interp.sample(moving.objects[0], interp.alpha(now)).x).toBeCloseTo(6);
    }
    interp.pushFrame(moving, 1000);
    expect(interp.alpha(1000)).toBeCloseTo(drawn);
    expect(interp.alpha(1000 + tick * .2)).toBeCloseTo(.8);
    expect(interp.alpha(1001)).toBeCloseTo(.8);
    interp.pushFrame(frame(42, 20), 1020);
    expect(interp.alpha(1020)).toBe(0);
    expect(interp.alpha(1020 + tick / 2)).toBeCloseTo(.5);
  });

  it('steps to an exact paused pose, including counter wrap, without replaying the preceding motion', () => {
    const frame = liveFrames();
    const interp = new FrameInterpolator();
    interp.pushFrame(frame(0xffff_ffff, 10, true), 10);
    const step = frame(0, 20, true);
    interp.pushFrame(step, 250);
    expect(interp.alpha(800)).toBe(0);
    expect(interp.sample(step.objects[0], 0).x).toBe(20);
    interp.pushFrame(frame(0, 20), 810);
    expect(interp.sample(step.objects[0], interp.alpha(812)).x).toBe(20);
    interp.pushFrame(frame(1, 30), 840);
    expect(interp.sample(step.objects[0], .5).x).toBe(25);
  });

  it('uses corrected same-tick poses at the next boundary and clears paused state on reconnect', () => {
    const frame = liveFrames();
    const interp = new FrameInterpolator();
    interp.pushFrame(frame(5, 5), 0);
    interp.pushFrame(frame(5, 10), 20);
    const next = frame(6, 20);
    interp.pushFrame(next, 33);
    expect(interp.sample(next.objects[0], 0).x).toBe(10);
    interp.pushFrame(frame(6, 20, true), 44);
    interp.reset();
    const restart = frame(1, 80);
    interp.pushFrame(restart, 1000);
    expect(interp.alpha(1000 + 1000 / 60)).toBeCloseTo(.5);
    expect(interp.sample(restart.objects[0], .5).x).toBe(80);
  });

  it('interpolates explicitly paused pack samples across a backward seek', () => {
    const frame = liveFrames();
    const interp = new FrameInterpolator();
    interp.setReplayPair(frame(11, 20, true), frame(12, 30, true));
    interp.setReplayPair(frame(8, 5, true), frame(9, 15, true));
    expect(interp.sample(frame(8, 5, true).objects[0], .75).x).toBeCloseTo(12.5);
  });

  it('snaps across teleports larger than threshold', () => {
    const demo = new OfflineDemoProvider();
    const interp = new FrameInterpolator();
    const f1 = demo.nextFrame();
    interp.pushFrame(f1, 0);

    const f2 = demo.nextFrame();
    f2.objects[0] = { ...f2.objects[0], position: [f2.objects[0].position[0] + 500, 20, f2.objects[0].position[2]] };
    interp.pushFrame(f2, 33);

    const sampled = interp.sample(f2.objects[0], 0.5);
    expect(sampled.x).toBe(f2.objects[0].position[0]);
  });
});

describe('house color texture parity', () => {
  it('matches Generals ZHC* texture detection and 16-step ramp', () => {
    expect(isHouseColorTextureName('ZHC_Tank.dds')).toBe(true);
    expect(isHouseColorTextureName('Art/Textures/zhcplane.tga')).toBe(true);
    expect(isHouseColorTextureName('AVDozer.dds')).toBe(false);
    expect(HOUSE_COLOR_SCALE.length).toBe(16);
    expect(HOUSE_COLOR_SCALE[0]).toBe(255);
    expect(HOUSE_COLOR_SCALE[15]).toBe(35);
  });
});

describe('offline demo provider', () => {
  it('generates valid heightmap and interactive command state', () => {
    const demo = new OfflineDemoProvider();
    expect(demo.world.heightmap).not.toBeNull();
    const f0 = demo.nextFrame();
    expect(f0.objects.length).toBeGreaterThan(10);

    demo.applyCommand({ type: 'select', ids: [10] });
    demo.applyCommand({ type: 'move', ids: [10], destination: [450, 20, 450] });
    const f1 = demo.nextFrame();
    const unit = f1.objects.find((o) => o.id === 10)!;
    expect(unit.selected).toBe(true);
    expect(unit.moveDestination).not.toBeNull();
  });
});

describe('generals.frame_trace.v2 parser & interpolation', () => {
  const validTrace = {
    schema: 'generals.frame_trace.v2',
    scenario: 'smoke_attack',
    final_frame: 2,
    frames: [
      {
        frame: 1,
        objects: [
          { id: 1, template: 'TraceHumvee', team: 'USA', position: [0, 0, 0], orientation: Math.PI - 0.1, health: 360, max_health: 360 },
        ],
      },
      {
        frame: 2,
        objects: [
          { id: 1, template: 'TraceHumvee', team: 'USA', position: [10, 4, 0], orientation: -Math.PI + 0.1, health: 350, max_health: 360 },
        ],
      },
    ],
  };

  it('parses valid traces and interpolates sub-frame position and wrapped yaw', () => {
    const trace = parseFrameTrace(validTrace);
    expect(trace.scenario).toBe('smoke_attack');
    expect(trace.firstFrame).toBe(1);
    expect(trace.finalFrame).toBe(2);

    const mid = sampleTraceFrame(trace, 1.5);
    expect(mid.objects).toHaveLength(1);
    // Z-up [x, y, z] -> Y-up [x, z, -y]
    expect(mid.objects[0].position[0]).toBeCloseTo(5, 4);
    expect(mid.objects[0].position[1]).toBeCloseTo(0, 4);
    expect(mid.objects[0].position[2]).toBeCloseTo(-2, 4);
    expect(Math.abs(wrapAnglePi(mid.objects[0].orientation - Math.PI))).toBeLessThan(0.01);
  });

  it('rejects bad schema, duplicate IDs, and non-increasing frames', () => {
    expect(() => parseFrameTrace({ ...validTrace, schema: 'wrong' })).toThrow();
    expect(() =>
      parseFrameTrace({
        ...validTrace,
        frames: [{ frame: 1, objects: [validTrace.frames[0].objects[0], validTrace.frames[0].objects[0]] }],
        final_frame: 1,
      }),
    ).toThrow();
    expect(() =>
      parseFrameTrace({
        ...validTrace,
        frames: [validTrace.frames[1], validTrace.frames[0]],
        final_frame: 1,
      }),
    ).toThrow();
  });

  it('TimelineController seeks, steps, loops, and advances cleanly', () => {
    const trace = createSampleFormationTrace();
    const tl = new TimelineController({ kind: 'trace', label: trace.scenario, trace });
    expect(tl.firstFrame).toBe(1);
    expect(tl.finalFrame).toBe(300);
    tl.seek(150);
    expect(tl.tick).toBe(150);
    tl.step(1);
    expect(tl.playing).toBe(false);
    expect(tl.tick).toBe(151);
    tl.playing = true;
    tl.loop = true;
    tl.seek(299.5);
    tl.advance(1 / 30);
    expect(tl.tick).toBeLessThan(5);
  });
});

describe('PerfMonitor', () => {
  it('computes p50/p95/p99 percentiles and resolves benchmark report', async () => {
    const monitor = new PerfMonitor(50);
    const reportPromise = monitor.startBenchmark(20);
    for (let i = 1; i <= 20; i++) {
      monitor.record(i, {
        backend: 'WebGL 2',
        mode: 'battle',
        drawCalls: 42,
        triangles: 12000,
        entities: 18,
        geometries: 10,
        textures: 8,
      });
    }
    const report = await reportPromise;
    expect(report.schema).toBe('generals.render_benchmark.v1');
    expect(report.samples).toBe(20);
    expect(report.p50FrameMs).toBe(10);
    expect(report.p95FrameMs).toBe(19);
    expect(report.p99FrameMs).toBe(20);
    expect(report.backend).toBe('WebGL 2');
  });
});
