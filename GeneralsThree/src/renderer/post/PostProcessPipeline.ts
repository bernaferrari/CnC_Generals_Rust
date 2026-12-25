// Linear HDR scene + depth, contact shading, filmic display transform and
// camera effects. FXAA runs on display colors before the separate HUD canvas.
import * as THREE from 'three';
import { FXAAShader } from 'three/addons/shaders/FXAAShader.js';
import type { CombatScene } from '../vfx/CombatScene.ts';
import { CombatVolumes, gasCompositeGLSL } from '../vfx/CombatVolumes.ts';
import { CombatBloom } from './CombatBloom.ts';

const MAX_SHOCKS = 6;
const DEFAULT_SUN = new THREE.Vector3(0.4, 0.8, 0.3).normalize();

export interface PostSettings {
  enabled: boolean;
  exposure: number;
  contrast: number;
  saturation: number;
  vignette: number;
  occlusion: number;
  antialias: boolean;
  bwMode: boolean;
  fadeType: number;
  fadeDiffuse: number;
}

// Rust GameClient/display/status_circle.rs blends packed ARGB directly.
// Saturate draws twice, with source * destination + destination * source
// and a normalized framebuffer clamp after each draw.
export function cameraFade(type: number, diffuse: number, scale: THREE.Vector3, bias: THREE.Vector3): void {
  scale.setScalar(1);
  bias.setScalar(0);
  if (type < 1 || type > 4) return;
  const value = type < 3 ? bias : scale;
  value.set((diffuse >>> 16) & 255, (diffuse >>> 8) & 255, diffuse & 255).divideScalar(255);
  if (type === 1) bias.negate();
  if (type === 3) scale.multiplyScalar(2).multiply(scale);
}

export class PostProcessPipeline {
  readonly settings: PostSettings = {
    enabled: true,
    exposure: 1,
    contrast: 1.02,
    saturation: 1.05,
    vignette: 0.1,
    occlusion: 0.7,
    antialias: true,
    bwMode: false,
    fadeType: 0,
    fadeDiffuse: 0,
  };

  private readonly target: THREE.WebGLRenderTarget;
  private readonly display: THREE.WebGLRenderTarget;
  private readonly quadScene = new THREE.Scene();
  private readonly quadCam = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);
  private readonly material: THREE.ShaderMaterial;
  private readonly fxaa: THREE.ShaderMaterial;
  private readonly quad: THREE.Mesh<THREE.PlaneGeometry, THREE.ShaderMaterial>;
  private readonly texel = new THREE.Vector2();
  private readonly volumes = new CombatVolumes();
  private readonly bloom = new CombatBloom();
  private readonly shocks = Array.from({ length: MAX_SHOCKS }, () => new THREE.Vector4());
  private readonly strengths = new Float32Array(MAX_SHOCKS);
  private readonly center = new THREE.Vector3();
  lastSceneDrawCalls = 0;
  lastSceneTriangles = 0;

  constructor(width: number, height: number) {
    this.target = new THREE.WebGLRenderTarget(width, height, {
      type: THREE.HalfFloatType,
      depthTexture: new THREE.DepthTexture(width, height, THREE.UnsignedIntType),
    });
    this.display = new THREE.WebGLRenderTarget(width, height, { depthBuffer: false });
    this.fxaa = new THREE.ShaderMaterial({
      ...FXAAShader,
      uniforms: { tDiffuse: { value: this.display.texture }, resolution: { value: this.texel } },
      depthTest: false, depthWrite: false, toneMapped: false,
    });
    this.material = new THREE.ShaderMaterial({
      uniforms: {
        tScene: { value: this.target.texture },
        tDepth: { value: this.target.depthTexture },
        tGas: { value: null },
        tBloom: { value: null },
        uHasGas: { value: false },
        uHasBloom: { value: false },
        uShocks: { value: this.shocks },
        uStrength: { value: this.strengths },
        uShockCount: { value: 0 },
        uTime: { value: 0 },
        uTexel: { value: this.texel },
        uFrustum: { value: new THREE.Vector4() },
        uOcclusion: { value: 0 },
        uExposure: { value: 1 },
        uContrast: { value: 1 },
        uSaturation: { value: 1 },
        uVignette: { value: 0 },
        uFadeScale: { value: new THREE.Vector3() },
        uFadeBias: { value: new THREE.Vector3() },
      },
      vertexShader: FXAAShader.vertexShader,
      fragmentShader: /* glsl */ `
        uniform sampler2D tScene;
        uniform sampler2D tDepth;
        uniform sampler2D tGas;
        uniform sampler2D tBloom;
        uniform bool uHasGas;
        uniform bool uHasBloom;
        uniform vec4 uShocks[${MAX_SHOCKS}];
        uniform float uStrength[${MAX_SHOCKS}];
        uniform int uShockCount;
        uniform float uTime;
        uniform vec2 uTexel;
        uniform vec4 uFrustum;
        uniform float uOcclusion;
        uniform float uExposure;
        uniform float uContrast;
        uniform float uSaturation;
        uniform float uVignette;
        uniform vec3 uFadeScale;
        uniform vec3 uFadeBias;
        varying vec2 vUv;

        ${gasCompositeGLSL}

        vec3 viewPoint(vec2 uv) {
          float d = texture2D(tDepth, uv).x;
          float z = uFrustum.z * uFrustum.w / mix(uFrustum.w, uFrustum.z, d);
          return vec3((uv * 2.0 - 1.0) * uFrustum.xy, -1.0) * z;
        }

        // Reconstruct a tangent using the nearer of the two neighbours, so
        // the ground behind a turret doesn't tilt its normal at the silhouette.
        vec3 tangentAt(vec3 p, vec2 stepUV) {
          vec3 a = viewPoint(vUv + stepUV) - p;
          vec3 b = p - viewPoint(vUv - stepUV);
          return abs(a.z) < abs(b.z) ? a : b;
        }

        float contactShade() {
          vec3 p = viewPoint(vUv);
          if (-p.z > 1500.0 || uOcclusion == 0.0) return 1.0;
          vec3 n = normalize(cross(tangentAt(p, vec2(uTexel.x, 0.0)),
                                   tangentAt(p, vec2(0.0, uTexel.y))));
          // Spiral samples in a small world-space hemisphere. Snap to pixel
          // centers to keep flat terrain flat when zooming and rotating.
          float radius = 8.0;
          float pixels = clamp(radius / (-2.0 * p.z * uFrustum.y * uTexel.y), 3.0, 36.0);
          vec2 dir = vec2(1.0, 0.0);
          float occ = 0.0;
          for (int i = 0; i < 12; ++i) {
            float r = (float(i) + 1.0) / 12.0;
            vec2 delta = round(dir * (1.0 + r * pixels)) * uTexel;
            vec3 diff = viewPoint(vUv + delta) - p;
            float len = max(0.001, length(diff));
            float horizon = max(0.0, (dot(n, diff) - 0.08) / len - 0.06);
            occ += horizon * (1.0 - smoothstep(0.0, radius, len));
            dir = mat2(-0.73737, 0.67549, -0.67549, -0.73737) * dir;
          }
          return 1.0 - min(0.58, occ * uOcclusion * 0.24) * (1.0 - smoothstep(900.0, 1500.0, -p.z));
        }

        // Refract only the air behind the pressure front. Opaque foreground
        // silhouettes must not swim when a charge detonates behind them.
        vec2 combatUv(vec3 bloom) {
          if (!uHasBloom && uShockCount == 0) return vUv;
          vec3 p = viewPoint(vUv);
          float reach = length(p);
          vec3 ray = p / reach;
          vec2 bend = vec2(0.0);
          for (int i = 0; i < uShockCount; ++i) {
            vec3 center = uShocks[i].xyz;
            float radius = uShocks[i].w;
            float along = dot(ray, center);
            if (along <= 0.0 || reach < along - radius) continue;
            vec3 radial = along * ray - center;
            float r = length(radial);
            float band = max(1.5, radius * 0.11);
            float d = (r - radius) / band;
            if (abs(d) >= 2.5) continue;
            float visible = smoothstep(along - radius, along - band, reach);
            float pressure = exp(-d * d) - 0.68 * exp(-2.0 * (d + 1.0) * (d + 1.0));
            bend += radial.xy / max(0.01, r) * (visible * pressure * uStrength[i]);
          }
          float heat = smoothstep(0.025, 0.9, bloom.r - bloom.b * 0.8);
          if (heat > 0.001) {
            vec2 q = (vUv - 0.5) * vec2(uFrustum.x / uFrustum.y, 1.0);
            float ripple = sin(q.x * 175.0 + 2.8 * sin(q.y * 68.0 - uTime * 7.0));
            bend += heat * vec2(ripple, 0.67 * sin(q.y * 240.0 - uTime * 16.0 + ripple));
          }
          vec2 warped = clamp(vUv + bend * uTexel * min(2.0, 1.0 / (900.0 * uTexel.y)), 0.0, 1.0);
          float edge = abs(viewPoint(warped).z - p.z) / max(-p.z, 1.0);
          return mix(warped, vUv, smoothstep(0.018, 0.08, edge));
        }

        void main() {
          vec3 bloom = uHasBloom ? texture2D(tBloom, vUv).rgb : vec3(0.0);
          vec2 uv = combatUv(bloom);
          vec4 gas = uHasGas ? sampleCombatGas(tGas, tDepth, uv) : vec4(0.0);
          vec3 surface = max(texture2D(tScene, uv).rgb, vec3(0.0)) * contactShade();
          vec3 x = (surface * (1.0 - gas.a) + gas.rgb + bloom * 0.29) * uExposure;
          vec3 mapped = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
          vec3 col = sRGBTransferOETF(vec4(mapped, 1.0)).rgb;
          col = (col - 0.5) * uContrast + 0.5;
          float lum = dot(col, vec3(0.299, 0.587, 0.114));
          col = mix(vec3(lum), col, uSaturation);
          vec2 d = vUv - 0.5;
          col *= 1.0 - uVignette * smoothstep(0.045, 0.54, dot(d, d));
          gl_FragColor = vec4(clamp(col * uFadeScale + uFadeBias, 0.0, 1.0), 1.0);
        }
      `,
      depthTest: false, depthWrite: false, toneMapped: false,
    });
    this.quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.material);
    this.quadScene.add(this.quad);
    this.resize(width, height);
  }

  resize(width: number, height: number): void {
    const w = Math.max(1, width), h = Math.max(1, height);
    this.texel.set(1 / w, 1 / h);
    this.target.setSize(w, h);
    this.display.setSize(w, h);
  }

  private updateShocks(combat: CombatScene, camera: THREE.PerspectiveCamera): number {
    let count = 0;
    for (const b of combat.blasts) {
      if (b.kind === 'muzzle' || b.kind === 'hit') continue;
      const duration = b.nuclear ? 1.65 : b.kind === 'atomic' ? 0.95 : 0.85;
      const phase = Math.min(1, b.age / duration);
      const radius = b.frontRadius ?? b.radius * (1 - (1 - phase) ** 2);
      const pressure = b.frontStrength ?? (1 - THREE.MathUtils.smoothstep(phase, 0.35, 1));
      if (!(radius > 2 && pressure > 0.01)) continue;
      const p = this.center.copy(b.position).applyMatrix4(camera.matrixWorldInverse);
      this.shocks[count].set(p.x, p.y, p.z, radius);
      this.strengths[count] = Math.min(1, pressure) * THREE.MathUtils.clamp(b.radius * 0.046, 0.75, 5.6);
      if (++count === MAX_SHOCKS) break;
    }
    return count;
  }

  render(renderer: THREE.WebGLRenderer, scene: THREE.Scene, camera: THREE.PerspectiveCamera,
    combat?: CombatScene, sunDir: THREE.Vector3 = DEFAULT_SUN): void {
    const s = this.settings;
    renderer.setRenderTarget(s.enabled ? this.target : null);
    renderer.render(scene, camera);
    this.lastSceneDrawCalls = renderer.info.render.calls;
    this.lastSceneTriangles = renderer.info.render.triangles;
    if (!s.enabled) return;

    const u = this.material.uniforms;
    const gas = combat && this.target.depthTexture
      ? this.volumes.render(renderer, camera, this.target.depthTexture, combat.plumes.bodies, combat.time, sunDir)
      : null;
    const hot = combat && (combat.blasts.some(b => b.age < 0.38)
      || (gas && combat.plumes.bodies.some(b => Math.max(b.emission.r, b.emission.g, b.emission.b) > 0.48)));
    const bloom = hot ? this.bloom.render(renderer, this.target, gas) : null;
    u.uTime.value = combat?.time ?? 0;
    u.tGas.value = gas;
    u.tBloom.value = bloom;
    u.uHasGas.value = gas !== null;
    u.uHasBloom.value = bloom !== null;
    u.uShockCount.value = combat ? this.updateShocks(combat, camera) : 0;
    const projection = camera.projectionMatrix.elements;
    u.uFrustum.value.set(1 / projection[0], 1 / projection[5], camera.near, camera.far);
    u.uOcclusion.value = s.occlusion;
    u.uExposure.value = s.exposure;
    u.uContrast.value = s.contrast;
    u.uSaturation.value = s.bwMode ? 0 : s.saturation;
    u.uVignette.value = s.vignette;
    cameraFade(s.fadeType, s.fadeDiffuse, u.uFadeScale.value, u.uFadeBias.value);
    renderer.setRenderTarget(s.antialias ? this.display : null);
    this.quad.material = this.material;
    renderer.render(this.quadScene, this.quadCam);
    if (s.antialias) {
      renderer.setRenderTarget(null);
      this.quad.material = this.fxaa;
      renderer.render(this.quadScene, this.quadCam);
    }
  }

  dispose(): void {
    this.volumes.dispose();
    this.bloom.dispose();
    this.target.dispose();
    this.display.dispose();
    this.material.dispose();
    this.fxaa.dispose();
    this.quad.geometry.dispose();
  }
}
