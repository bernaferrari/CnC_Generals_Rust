import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import { openingFocus } from '../camera/OpeningView.ts';
import { RtsCameraController } from '../camera/RtsCameraController.ts';
import { FrameInterpolator } from '../protocol/EngineClient.ts';
import { OfflineDemoProvider } from '../protocol/OfflineDemoProvider.ts';
import { TimelineController } from '../protocol/TracePlayer.ts';
import { encodeUint8, type WireFrame } from '../protocol/types.ts';
import { EffectLights } from './EffectLights.ts';
import { FowSystem } from './fow/FowSystem.ts';
import { cameraFade } from './post/PostProcessPipeline.ts';
import { SunShadow } from './SunShadow.ts';

describe('battle camera', () => {
  it('lights nearby models with the strongest visible flashes and clears expired lights', () => {
    const effects = new EffectLights();
    const camera = new THREE.PerspectiveCamera(45, 1, 1, 500);
    effects.update([1, 2, 3, 4, 5, 100].map(intensity => ({
      position: [0, 0, intensity === 100 ? 80 : -80],
      color: [1, 0.4, 0], radius: 20, intensity,
    })), camera);
    const levels = effects.lights.map(light => Math.round(light.intensity / (0.55 * Math.PI)));
    expect(levels.sort()).toEqual([2, 3, 4, 5]);
    effects.update([], camera);
    expect(effects.lights.every(light => light.intensity === 0)).toBe(true);
  });

  it('opens on the local completed HQ and falls back to the map camera', () => {
    const demo = new OfflineDemoProvider();
    const frame = demo.nextFrame();
    const hq = frame.objects.find(o => o.templateName === 'AmericaCommandCenter')!;
    const focus = openingFocus(demo.world, frame)!;
    expect(focus[0]).toBe(hq.position[0]);
    expect(focus[2]).toBeGreaterThan(hq.position[2]);
    hq.underConstruction = true;
    expect(openingFocus(demo.world, frame)).toEqual(demo.world.initialCameraPosition);
  });

  it('keeps all four ground corners inside the fitted sun shadow when rotating and zooming', () => {
    const ctrl = new RtsCameraController(new THREE.PerspectiveCamera(38, 16 / 9));
    const sun = new THREE.DirectionalLight();
    const shadow = new SunShadow();
    for (const [distance, yaw] of [[415, 0], [170, 1.6], [780, -0.7]]) {
      Object.assign(ctrl, { distance, yaw });
      ctrl.focusAt(450 + distance, 1700 - distance);
      shadow.fit(sun, new THREE.Vector3(0.85, 0.5, -0.13).normalize(), ctrl);
      sun.shadow.updateMatrices(sun);
      const corners = ctrl.getGroundFrustumCorners(ctrl.target.y);
      expect(corners).toHaveLength(4);
      for (const [x, z] of corners) {
        const point = new THREE.Vector3(x, ctrl.target.y, z).applyMatrix4(sun.shadow.matrix);
        for (const component of point.toArray()) {
          expect(component).toBeGreaterThan(0);
          expect(component).toBeLessThan(1);
        }
      }
    }
  });

  it('applies the packed fade multiplier directly, including the last Lone Eagle fade frame', () => {
    const scale = new THREE.Vector3(), bias = new THREE.Vector3();
    cameraFade(4, 0xfff7f7f7, scale, bias);
    expect(scale.x).toBeCloseTo(247 / 255);
    cameraFade(4, 0xff000000, scale, bias);
    expect(scale.toArray()).toEqual([0, 0, 0]);
    cameraFade(3, 0xff80ff00, scale, bias);
    expect(scale.x).toBeCloseTo((2 * 128 / 255) ** 2);
    expect(scale.y).toBe(4);
    cameraFade(1, 0xffff0000, scale, bias);
    expect(bias.x).toBe(-1);
    cameraFade(2, 0xff0000ff, scale, bias);
    expect(bias.z).toBe(1);
    cameraFade(0, 0xff000000, scale, bias);
    expect(scale.toArray()).toEqual([1, 1, 1]);
    expect(bias.toArray()).toEqual([0, 0, 0]);
  });
});

describe('sparse scene updates', () => {
  it('reuses the red texture, honors shell bypass and accepts a reused revision after a map switch', () => {
    const canvas = vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    const fow = new FowSystem();
    try {
      const grid = new OfflineDemoProvider().nextFrame().fowGrid!;
      fow.update(grid, 2, true);
      expect(fow.uniforms.uShroudActive.value).toBe(0);
      fow.update(undefined, 2, false);
      expect(fow.uniforms.uShroudActive.value).toBe(1);
      expect(fow.uniforms.uShroudSize.value.x).toBe(grid.textureWidth * grid.cellSizeXz[0]);
      const texture = fow.uniforms.uShroudTex.value;
      expect(texture.format).toBe(THREE.RedFormat);
      const dark = { ...grid, texelsB64: encodeUint8(new Uint8Array(grid.textureWidth * grid.textureHeight)) };
      fow.update(dark, 3, false);
      expect(fow.uniforms.uShroudTex.value).toBe(texture);
      expect((texture.image.data as Uint8Array)[0]).toBe(0);
      fow.reset();
      expect(fow.uniforms.uShroudActive.value).toBe(0);
      fow.update(grid, 3, false);
      expect((texture.image.data as Uint8Array)[0]).toBeGreaterThan(0);
    } finally {
      fow.dispose();
      canvas.mockRestore();
    }
  });

  it('restores shroud and neighboring poses after a seek, then holds the final frame of a fade-in', () => {
    const original = new OfflineDemoProvider().nextFrame();
    const frames: WireFrame[] = [0, 1, 2, 3].map(i => ({
      ...original,
      frame: i + 10,
      cameraCommands: { ...original.cameraCommands, fadeType: i === 0 ? 4 : 0 },
      objects: [{ ...original.objects[0], position: [i * 20, 0, 0] }],
      fowRevision: i < 2 ? 1 : 2,
      fowGrid: i % 2 ? undefined : { ...original.fowGrid!, originXz: [i, 0] },
    }));
    const timeline = new TimelineController({ kind: 'pack', frames, label: 'demo' });
    const interpolator = new FrameInterpolator();
    for (const tick of [10.5, 10.8, 12.25, 13, 11.5]) {
      timeline.seek(tick);
      const { frame, nextFrame, alpha } = timeline.sample();
      interpolator.setReplayPair(frame, nextFrame);
      expect(frame.fowGrid).toBe(frames[tick < 12 ? 0 : 2].fowGrid);
      expect(interpolator.sample(frame.objects[0], alpha).x).toBeCloseTo((tick - 10) * 20);
    }
    timeline.advance(1);
    expect(timeline.playing).toBe(false);
    expect(timeline.tick).toBe(13);
    timeline.setPlaying(true);
    expect(timeline.tick).toBe(10);
  });
});
