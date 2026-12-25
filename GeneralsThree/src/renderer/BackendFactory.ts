// Render backend factory supporting default WebGL 2 (with custom GLSL3 shaders
// and ACES+sRGB post-processing) and optional WebGPU (`?backend=webgpu`) using
// Three.js `WebGPURenderer` with automatic graceful fallback to WebGL 2.

import * as THREE from 'three';

export type GpuBackendPreference = 'webgl2' | 'webgpu';
export type ResolvedGpuBackend = 'WebGL 2' | 'WebGPU';

export interface RenderBackend {
  renderer: THREE.WebGLRenderer;
  label: ResolvedGpuBackend;
  isWebGPU: boolean;
  setRenderTarget?: (target: THREE.WebGLRenderTarget | null) => void;
  capabilities: { getMaxAnisotropy: () => number };
  shadowMap: { enabled: boolean; type: THREE.ShadowMapType };
  info: { render: { calls: number; triangles: number }; memory: { geometries: number; textures: number } };
  dispose: () => void;
}

export async function createRenderBackend(
  canvas: HTMLCanvasElement,
  preference: GpuBackendPreference,
): Promise<RenderBackend> {
  if (preference === 'webgpu') {
    try {
      // Dynamic import keeps `three/webgpu` out of the default WebGL 2 critical path.
      const webgpuMod = (await import('three/webgpu' as string)) as {
        WebGPURenderer: new (opts: { canvas: HTMLCanvasElement; antialias: boolean }) => {
          init: () => Promise<void>;
          backend?: { isWebGPUBackend?: boolean };
          setPixelRatio: (dpr: number) => void;
          setSize: (w: number, h: number, updateStyle?: boolean) => void;
          render: (scene: THREE.Scene, camera: THREE.Camera) => void;
          toneMapping: THREE.ToneMapping;
          toneMappingExposure: number;
          outputColorSpace: THREE.ColorSpace;
          shadowMap: { enabled: boolean; type: THREE.ShadowMapType };
          info: { render: { calls: number; triangles: number }; memory: { geometries: number; textures: number } };
          dispose: () => void;
        };
      };
      const gpu = new webgpuMod.WebGPURenderer({ canvas, antialias: true });
      await gpu.init();
      gpu.setPixelRatio(Math.min(2, window.devicePixelRatio || 1));
      gpu.toneMapping = THREE.ACESFilmicToneMapping;
      gpu.toneMappingExposure = 1.05;
      gpu.outputColorSpace = THREE.SRGBColorSpace;
      gpu.shadowMap.enabled = true;
      const isNativeWebGpu = Boolean(gpu.backend && gpu.backend.isWebGPUBackend);
      return {
        renderer: gpu as unknown as THREE.WebGLRenderer,
        label: isNativeWebGpu ? 'WebGPU' : 'WebGL 2',
        isWebGPU: true, // Uses Three.js node/standard materials (WebGPURenderer pipeline).
        capabilities: { getMaxAnisotropy: () => 4 },
        shadowMap: gpu.shadowMap,
        info: gpu.info,
        dispose: () => gpu.dispose(),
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

  return {
    renderer: webgl,
    label: 'WebGL 2',
    isWebGPU: false,
    setRenderTarget: (target) => webgl.setRenderTarget(target),
    capabilities: webgl.capabilities,
    shadowMap: webgl.shadowMap,
    info: webgl.info,
    dispose: () => webgl.dispose(),
  };
}
