// Flowing rivers and standing water. See GameClient/src/terrain/shaders/
// water_river.wgsl and water_surface.wgsl for the bed and shoreline model.
import * as THREE from 'three';
import type { WireFrame, WireWorld } from '../../protocol/types.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import { makeWaveField, waterGeometry } from './WaterSurface.ts';
import { waterFragment, waterVertex } from './WaterShaders.ts';

const MAX_LIGHTS = 12;
const MAX_ROTORS = 4;

export interface WaterSettings {
  caustics: number;
  foam: number;
  clarity: number;
  waveSpeed: number;
}

interface HeightTexture {
  texture: THREE.DataTexture | null;
  minX: number;
  minZ: number;
  sizeX: number;
  sizeZ: number;
}

export class WaterRenderer {
  readonly group = new THREE.Group();
  private material: THREE.ShaderMaterial | THREE.MeshStandardMaterial | null = null;
  private waves: THREE.DataTexture | null = null;
  useStandardMaterials = false;
  readonly settings: WaterSettings = {
    caustics: 1.0,
    foam: 1.0,
    clarity: 1.0,
    waveSpeed: 1.0,
  };

  constructor(private readonly fow: FowSystem) {
    this.group.name = 'water-root';
  }

  build(world: WireWorld, heightTex: HeightTexture): void {
    this.clear();
    for (const area of world.waterAreas) {
      const geometry = waterGeometry(area);
      if (!geometry) continue;

      this.material ??= this.createMaterial(world, heightTex);
      const mesh = new THREE.Mesh(geometry, this.material);
      mesh.receiveShadow = true;
      mesh.renderOrder = 1;
      this.group.add(mesh);
    }
  }

  private createMaterial(world: WireWorld, bed: HeightTexture): THREE.ShaderMaterial | THREE.MeshStandardMaterial {
    const rules = world.waterRules;
    const [r, g, b, a] = rules.surfaceColor;
    const color = (r + g + b < 0.02 ? new THREE.Color(0.12, 0.34, 0.46) : new THREE.Color(r, g, b))
      .convertSRGBToLinear();
    const opacity = THREE.MathUtils.clamp(a || 0.82, 0.55, 1.0);
    if (this.useStandardMaterials) {
      return new THREE.MeshStandardMaterial({
        color,
        transparent: true,
        opacity: Math.min(0.84, opacity),
        roughness: 0.16,
        depthWrite: false,
      });
    }

    const sunDir = new THREE.Vector3(...world.lighting.sunDirection).normalize();
    if (sunDir.y < 0) sunDir.negate();
    this.waves ??= makeWaveField();
    return new THREE.ShaderMaterial({
      lights: true,
      defines: { MAX_WATER_LIGHTS: MAX_LIGHTS, MAX_ROTORS },
      transparent: true,
      depthWrite: false,
      uniforms: {
        ...THREE.UniformsUtils.clone(THREE.UniformsLib.lights),
        ...this.fow.uniforms,
        uTime: { value: 0 },
        uHasBed: { value: bed.texture !== null },
        uHeightTex: { value: bed.texture },
        uHeightOrigin: { value: new THREE.Vector2(bed.minX, bed.minZ) },
        uHeightSize: { value: new THREE.Vector2(bed.sizeX, bed.sizeZ) },
        uWaves: { value: this.waves },
        uWaterColor: { value: color },
        uSunDir: { value: sunDir },
        uSunColor: { value: new THREE.Color(...world.lighting.sunColor) },
        uLightCount: { value: 0 },
        uLightPos: { value: Array.from({ length: MAX_LIGHTS }, () => new THREE.Vector4()) },
        uLightColor: { value: Array.from({ length: MAX_LIGHTS }, () => new THREE.Vector4()) },
        uRotorCount: { value: 0 },
        uRotors: { value: Array.from({ length: MAX_ROTORS }, () => new THREE.Vector4()) },
        uDaylight: { value: world.isNight ? 0.32 : 1.0 },
        uFogColor: { value: new THREE.Color(...world.fog.color) },
        uFogStart: { value: world.fog.enabled ? world.fog.start : 0 },
        uFogEnd: { value: world.fog.enabled ? world.fog.end : 0 },
        uCaustics: { value: this.settings.caustics },
        uFoam: { value: this.settings.foam },
        uClarity: { value: this.settings.clarity },
        uBaseOpacity: { value: opacity },
        uClearDepth: { value: THREE.MathUtils.clamp(rules.transparentWaterDepth, 3, 7) },
      },
      vertexShader: waterVertex,
      fragmentShader: waterFragment,
    });
  }

  update(time: number, sunDir: THREE.Vector3, sunColor: THREE.Color, sunIntensity = 1, frame?: WireFrame,
    lights = frame?.dynamicLights ?? []): void {
    if (!(this.material instanceof THREE.ShaderMaterial)) return;
    const u = this.material.uniforms;
    u.uTime.value = time * this.settings.waveSpeed;
    u.uSunDir.value.copy(sunDir).normalize();
    u.uSunColor.value.copy(sunColor).multiplyScalar(sunIntensity);
    u.uCaustics.value = this.settings.caustics;
    u.uFoam.value = this.settings.foam;
    u.uClarity.value = this.settings.clarity;

    u.uLightCount.value = 0;
    u.uRotorCount.value = 0;
    if (!frame) return;
    for (const light of lights) {
      if (u.uLightCount.value >= MAX_LIGHTS) break;
      const i = u.uLightCount.value++;
      u.uLightPos.value[i].set(...light.position, light.radius);
      u.uLightColor.value[i].set(...light.color, light.intensity);
    }
    for (const obj of frame.objects) {
      if (u.uRotorCount.value >= MAX_ROTORS) break;
      if (obj.objectType !== 'aircraft' || obj.destroyed || obj.effectivelyStealthed || obj.presentationOpacity <= 0.04) continue;
      if (this.fow.enabled && !frame.fowShellBypass && obj.fowAlpha <= 0.04) continue;
      if (!/comanche|helix|chinook|helicopter|littlebird/i.test(obj.templateName)) continue;
      const radius = THREE.MathUtils.clamp(obj.selectionRadius * 2.3, 22, 48);
      u.uRotors.value[u.uRotorCount.value++].set(...obj.position, radius);
    }
  }

  updateFog(enabled: boolean, color: THREE.Color, start: number, end: number): void {
    if (!(this.material instanceof THREE.ShaderMaterial)) return;
    const u = this.material.uniforms;
    u.uFogColor.value.copy(color);
    u.uFogStart.value = enabled ? start : 0;
    u.uFogEnd.value = enabled ? end : 0;
  }

  clear(): void {
    for (const child of this.group.children) {
      if (child instanceof THREE.Mesh) child.geometry.dispose();
    }
    this.group.clear();
    this.material?.dispose();
    this.material = null;
  }

  dispose(): void {
    this.clear();
    this.waves?.dispose();
    this.waves = null;
  }
}
