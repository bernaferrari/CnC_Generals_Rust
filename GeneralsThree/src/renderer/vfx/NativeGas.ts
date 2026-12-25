import { DataTexture, DepthTexture, FloatType, HalfFloatType, LinearFilter, MeshBasicNodeMaterial,
  QuadMesh, RedFormat, RenderTarget, RGBAFormat, Vector2, type PerspectiveCamera, type Scene,
  type Vector3, type WebGPURenderer } from 'three/webgpu';
import { sampler, screenUV, texture, texture3D, uniform, vec2, wgslFn } from 'three/tsl';
import type { CombatScene } from './CombatScene.ts';
import { CombatVolumes, volumeMip } from './CombatVolumes.ts';
import march from './CombatGas.wgsl?raw';
import composite from './GasComposite.wgsl?raw';

type Frame = NonNullable<ReturnType<CombatVolumes['prepare']>>;

function fullscreen() {
  const material = new MeshBasicNodeMaterial();
  material.depthTest = material.depthWrite = material.fog = false;
  return material;
}

export class NativeGas {
  readonly volumes = new CombatVolumes();
  private readonly size = new Vector2();
  private readonly depth = new DepthTexture(1, 1, FloatType);
  private readonly world = new RenderTarget(1, 1, { type: HalfFloatType, samples: 4 });
  private readonly low = new RenderTarget(1, 1, { type: HalfFloatType, depthBuffer: false });
  private readonly marchMaterial = fullscreen();
  private readonly resolveMaterial = fullscreen();
  private readonly quad = new QuadMesh(this.marchMaterial);
  private readonly time = uniform(0);
  private readonly night = uniform(0);
  private readonly steps = uniform(40, 'int');
  private readonly fireCount = uniform(0, 'int');
  private readonly resolution = uniform(new Vector2());
  private coarse?: ReturnType<typeof volumeMip>;
  private counts?: DataTexture;
  private lights?: DataTexture;

  constructor() {
    // The setter links the texture to its owning target for WebGPU sample counts.
    this.world.depthTexture = this.depth;
  }

  private init(frame: Frame, camera: PerspectiveCamera) {
    this.counts = new DataTexture(frame.counts, frame.columns, frame.rows, RedFormat);
    this.lights = new DataTexture(new Float32Array(frame.fires.length * 8), 2, frame.fires.length, RGBAFormat, FloatType);
    this.coarse = volumeMip(frame.noise);
    frame.noise.generateMipmaps = false;
    frame.noise.minFilter = LinearFilter;
    const noise = texture3D(frame.noise);
    const depth = texture(this.depth);
    this.marchMaterial.fragmentNode = wgslFn(march)(screenUV, depth, texture(frame.candidates),
      texture(frame.fields), noise, texture3D(this.coarse), sampler(noise), texture(this.counts), texture(this.lights),
      uniform(camera.projectionMatrixInverse), uniform(camera.matrixWorld), uniform(frame.sun),
      this.time, this.night, this.fireCount, this.steps, vec2(frame.columns, frame.rows), this.resolution);
    const gas = texture(this.low.texture);
    this.resolveMaterial.fragmentNode = wgslFn(composite)(screenUV, texture(this.world.texture), gas, sampler(gas), depth, this.fireCount);
  }

  render(renderer: WebGPURenderer, scene: Scene, camera: PerspectiveCamera, combat: CombatScene,
    sun: Vector3, night: boolean) {
    renderer.getDrawingBufferSize(this.size);
    const { x, y } = this.size;
    const frame = this.volumes.prepare(camera, x, y, combat.plumes.bodies, sun, night, true);
    if (!frame) return renderer.render(scene, camera);

    this.world.setSize(x, y);
    this.low.setSize(frame.w, frame.h);
    if (!this.counts) this.init(frame, camera);
    this.counts!.needsUpdate = true;
    const data = this.lights!.image.data as Float32Array;
    for (let i = 0; i < frame.fireCount; i++) {
      frame.fires[i].toArray(data, i * 8);
      frame.colors[i].toArray(data, i * 8 + 4);
    }
    this.lights!.needsUpdate = true;
    this.resolution.value.set(frame.w, frame.h);
    this.steps.value = frame.steps;
    this.fireCount.value = frame.fireCount;
    this.time.value = combat.time;
    this.night.value = night ? 1 : 0;
    const previous = renderer.getRenderTarget();
    try {
      renderer.setRenderTarget(this.world);
      renderer.render(scene, camera);
      renderer.setRenderTarget(this.low);
      this.quad.material = this.marchMaterial;
      this.quad.render(renderer);
    } finally {
      renderer.setRenderTarget(previous);
    }
    this.quad.material = this.resolveMaterial;
    this.quad.render(renderer);
  }

  dispose() {
    this.world.dispose();
    this.low.dispose();
    this.volumes.dispose();
    this.coarse?.dispose();
    this.counts?.dispose();
    this.lights?.dispose();
    this.marchMaterial.dispose();
    this.resolveMaterial.dispose();
  }
}
