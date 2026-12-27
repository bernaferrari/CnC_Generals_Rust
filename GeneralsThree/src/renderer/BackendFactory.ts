// Full-quality WebGL scene with an optional WebGPU image resolve, or a
// separate native Three.js WebGPURenderer for native WGSL water and combat volumes.
import type { NativeGas } from './vfx/NativeGas.ts';
import { NativeBatches } from './NativeBatches.ts';
import type { WebGpuResolve } from './post/WebGpuResolve.ts';
import * as THREE from 'three';

export type GpuBackendPreference = 'webgl2' | 'webgpu' | 'webgpu-native';
export type ResolvedGpuBackend = 'WebGL 2' | 'WebGPU' | 'WebGL 2 + WebGPU';

export interface RenderBackend {
  renderer: THREE.WebGLRenderer;
  resolve?: WebGpuResolve;
  nativeBatches?: NativeBatches;
  gas?: NativeGas;
  gpu?: import('three/webgpu').WebGPURenderer;
  shroud?: typeof import('./fow/NativeShroud.ts').nativeShroud;
  wind?: typeof import('./terrain/NativeWind.ts').nativeWind;
  ground?: typeof import('./terrain/NativeGround.ts').nativeGround;
  water?: typeof import('./water/NativeWater.ts').nativeWater;
  label: ResolvedGpuBackend;
  isWebGPU: boolean;
  setRenderTarget?: (target: THREE.WebGLRenderTarget | null) => void;
  capabilities: { getMaxAnisotropy: () => number };
  shadowMap: { enabled: boolean; type: THREE.ShadowMapType | null };
  info: { render: { calls: number; drawCalls?: number; triangles: number }; memory: { geometries: number; textures: number } };
  dispose: () => void;
}

export async function createRenderBackend(
  canvas: HTMLCanvasElement,
  preference: GpuBackendPreference,
): Promise<RenderBackend> {
  if (preference === 'webgpu-native' && navigator.gpu) {
    try {
      // Dynamic import keeps `three/webgpu` out of the default WebGL 2 critical path.
      const { WebGPURenderer } = await import('three/webgpu');
      const { materialColor, attribute } = await import('three/tsl');
      const nativeBatches = new NativeBatches(materialColor.mul(attribute('color', 'vec4')));
      const gpu = new WebGPURenderer({ canvas, antialias: true });
      await gpu.init();
      gpu.setPixelRatio(Math.min(2, window.devicePixelRatio || 1));
      gpu.toneMapping = THREE.ACESFilmicToneMapping;
      gpu.toneMappingExposure = 1.05;
      gpu.outputColorSpace = THREE.SRGBColorSpace;
      gpu.shadowMap.enabled = true;
      const isNativeWebGpu = 'isWebGPUBackend' in gpu.backend && !!gpu.backend.isWebGPUBackend;
      const gas = isNativeWebGpu ? new (await import('./vfx/NativeGas.ts')).NativeGas() : undefined;
      return {
        gpu,
        gas,
        shroud: isNativeWebGpu ? (await import('./fow/NativeShroud.ts')).nativeShroud : undefined,
        wind: isNativeWebGpu ? (await import('./terrain/NativeWind.ts')).nativeWind : undefined,
        ground: isNativeWebGpu ? (await import('./terrain/NativeGround.ts')).nativeGround : undefined,
        water: isNativeWebGpu ? (await import('./water/NativeWater.ts')).nativeWater : undefined,
        renderer: gpu as unknown as THREE.WebGLRenderer,
        nativeBatches,
        label: isNativeWebGpu ? 'WebGPU' : 'WebGL 2',
        isWebGPU: true, // Uses Three.js node/standard materials (WebGPURenderer pipeline).
        capabilities: { getMaxAnisotropy: () => 4 },
        shadowMap: gpu.shadowMap,
        info: gpu.info,
        dispose: () => { gas?.dispose(); gpu.dispose(); },
      };
    } catch (err) {
      console.warn('[GeneralsThree] WebGPURenderer init failed; falling back to WebGL 2:', err);
    }
  }

  const webgl = new THREE.WebGLRenderer({
    canvas,
    antialias: true,
    powerPreference: 'high-performance',
    preserveDrawingBuffer: true,
  });
  webgl.setPixelRatio(Math.min(2, window.devicePixelRatio || 1));
  webgl.shadowMap.enabled = true;
  webgl.shadowMap.type = THREE.PCFSoftShadowMap;
  webgl.toneMapping = THREE.ACESFilmicToneMapping;
  webgl.toneMappingExposure = 1.05;
  webgl.outputColorSpace = THREE.SRGBColorSpace;

  let resolve: WebGpuResolve | undefined;
  if (preference === 'webgpu') {
    try {
      const { createWebGpuResolve } = await import('./post/WebGpuResolve.ts');
      resolve = await createWebGpuResolve(canvas);
    } catch (err) {
      console.warn('Using WebGL 2 image resolve', err);
    }
  }
  return {
    renderer: webgl,
    resolve,
    get label(): ResolvedGpuBackend { return resolve?.active ? 'WebGL 2 + WebGPU' : 'WebGL 2'; },
    isWebGPU: false,
    setRenderTarget: (target) => webgl.setRenderTarget(target),
    capabilities: webgl.capabilities,
    shadowMap: webgl.shadowMap,
    info: webgl.info,
    dispose: () => { resolve?.dispose(); webgl.dispose(); },
  };
}
