import * as THREE from 'three';
import { FXAAShader } from 'three/addons/shaders/FXAAShader.js';

// Dual-filter bloom on linear radiance. Extract from the visible gas and the
// HDR surface behind it, never from the HUD or the tonemapped framebuffer.
export class CombatBloom {
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);
  private readonly quad = new THREE.PlaneGeometry(2, 2);
  private readonly levels = [4, 8, 16, 32, 16, 8].map(divisor => ({
    divisor, target: new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType, depthBuffer: false }),
  }));
  private readonly material = new THREE.ShaderMaterial({
    uniforms: {
      uStage: { value: 0 }, tSource: { value: null }, tDetail: { value: null },
      tGas: { value: null }, uHasGas: { value: false },
    },
    vertexShader: FXAAShader.vertexShader,
    fragmentShader: /* glsl */ `
      uniform sampler2D tSource;
      uniform sampler2D tDetail;
      uniform sampler2D tGas;
      uniform int uStage;
      uniform bool uHasGas;
      varying vec2 vUv;

      vec3 highlights(vec2 p) {
        vec4 gas = uHasGas ? texture2D(tGas, p) : vec4(0.0);
        vec3 c = texture2D(tSource, p).rgb * (1.0 - gas.a) + gas.rgb;
        float peak = max(c.r, max(c.g, c.b));
        // Soft knee removes ordinary sunlit ground and keeps the hue of
        // coloured fire. Limit isolated, very bright sparks before filtering.
        float knee = clamp(peak - 0.90, 0.0, 1.2);
        float brightness = max(peak - 1.5, knee * knee / 2.4);
        return c * (min(8.0, brightness) / max(peak, 0.001));
      }

      void main() {
        vec2 d = 1.0 / vec2(textureSize(tSource, 0));
        vec2 crossStep = d * vec2(-1.0, 1.0);
        vec3 c;
        if (uStage == 0) {
          c = 0.25 * (highlights(vUv + d) + highlights(vUv - d)
                    + highlights(vUv + crossStep) + highlights(vUv - crossStep));
        } else if (uStage == 1) {
          c = 0.5 * texture2D(tSource, vUv).rgb;
          c += 0.125 * (texture2D(tSource, vUv + d).rgb + texture2D(tSource, vUv - d).rgb
                     + texture2D(tSource, vUv + crossStep).rgb + texture2D(tSource, vUv - crossStep).rgb);
        } else {
          // A tent filter at each coarser level gives the hot centre a broad
          // shoulder without drawing a sharp copy of the original highlight.
          d *= 0.65;
          crossStep *= 0.65;
          c = 0.25 * (texture2D(tSource, vUv + d).rgb + texture2D(tSource, vUv - d).rgb
                    + texture2D(tSource, vUv + crossStep).rgb + texture2D(tSource, vUv - crossStep).rgb);
          c = mix(c, texture2D(tDetail, vUv).rgb, 0.32);
        }
        gl_FragColor = vec4(c, 1.0);
      }
    `,
    depthTest: false, depthWrite: false, toneMapped: false,
  });

  constructor() {
    this.scene.add(new THREE.Mesh(this.quad, this.material));
  }

  render(renderer: THREE.WebGLRenderer, scene: THREE.WebGLRenderTarget, gas: THREE.Texture | null): THREE.Texture {
    const u = this.material.uniforms;
    u.tGas.value = gas;
    u.uHasGas.value = gas !== null;
    u.tSource.value = scene.texture;
    for (let i = 0; i < this.levels.length; ++i) {
      const { target, divisor } = this.levels[i];
      target.setSize(Math.ceil(scene.width / divisor), Math.ceil(scene.height / divisor));
      u.uStage.value = i === 0 ? 0 : i <= 3 ? 1 : 2;
      u.tDetail.value = i > 3 ? this.levels[6 - i].target.texture : null;
      renderer.setRenderTarget(target);
      renderer.render(this.scene, this.camera);
      u.tSource.value = target.texture;
    }
    return this.levels[this.levels.length - 1].target.texture;
  }

  dispose(): void {
    this.quad.dispose();
    this.material.dispose();
    for (const { target } of this.levels) target.dispose();
  }
}
