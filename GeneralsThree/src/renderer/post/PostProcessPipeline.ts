// Lightweight post-processing pipeline using Three.js WebGLRenderTarget:
// exposure, contrast/saturation look-dev sliders, B&W mode (`camera_bw_mode`),
// and fullscreen camera fade (`ADD`/`SUBTRACT`/`SATURATE`/`MULTIPLY`).

import * as THREE from 'three';

export interface PostSettings {
  enabled: boolean;
  exposure: number;
  contrast: number;
  saturation: number;
  vignette: number;
  bwMode: boolean;
  fadeType: number;
  fadeIntensity: number;
}

export class PostProcessPipeline {
  readonly settings: PostSettings = {
    enabled: true,
    exposure: 1.0,
    contrast: 1.05,
    saturation: 1.08,
    vignette: 0.16,
    bwMode: false,
    fadeType: 0,
    fadeIntensity: 0,
  };

  private target: THREE.WebGLRenderTarget;
  private readonly quadScene = new THREE.Scene();
  private readonly quadCam = new THREE.OrthographicCamera(-1, 1, 1, -1, 0, 1);
  private readonly material: THREE.ShaderMaterial;
  lastSceneDrawCalls = 0;
  lastSceneTriangles = 0;

  constructor(width: number, height: number) {
    this.target = new THREE.WebGLRenderTarget(Math.max(1, width), Math.max(1, height), {
      minFilter: THREE.LinearFilter,
      magFilter: THREE.LinearFilter,
      format: THREE.RGBAFormat,
      type: THREE.HalfFloatType,
    });

    this.material = new THREE.ShaderMaterial({
      uniforms: {
        tScene: { value: this.target.texture },
        uExposure: { value: this.settings.exposure },
        uContrast: { value: this.settings.contrast },
        uSaturation: { value: this.settings.saturation },
        uVignette: { value: this.settings.vignette },
        uBw: { value: 0 },
        uFadeType: { value: 0 },
        uFadeIntensity: { value: 0 },
      },
      vertexShader: /* glsl */ `
        varying vec2 vUv;
        void main() {
          vUv = uv;
          gl_Position = vec4(position.xy, 0.0, 1.0);
        }
      `,
      fragmentShader: /* glsl */ `
        precision highp float;
        uniform sampler2D tScene;
        uniform float uExposure;
        uniform float uContrast;
        uniform float uSaturation;
        uniform float uVignette;
        uniform float uBw;
        uniform int uFadeType;
        uniform float uFadeIntensity;
        varying vec2 vUv;

        vec3 acesFilm(vec3 x) {
          const float a = 2.51;
          const float b = 0.03;
          const float c = 2.43;
          const float d = 0.59;
          const float e = 0.14;
          return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
        }

        void main() {
          vec3 col = texture2D(tScene, vUv).rgb * uExposure;
          // Three.js writes linear colors to render targets; apply ACES + sRGB encode.
          col = acesFilm(col);
          col = pow(max(col, vec3(0.0)), vec3(1.0 / 2.2));
          col = (col - 0.5) * uContrast + 0.5;
          float lum = dot(col, vec3(0.299, 0.587, 0.114));
          col = mix(vec3(lum), col, mix(uSaturation, 0.0, uBw));

          if (uVignette > 0.001) {
            vec2 d = vUv - 0.5;
            float v = 1.0 - dot(d, d) * uVignette * 2.2;
            col *= clamp(v, 0.55, 1.0);
          }

          if (uFadeIntensity > 0.001) {
            if (uFadeType == 1) col -= vec3(uFadeIntensity);
            else if (uFadeType == 2) col += vec3(uFadeIntensity);
            else if (uFadeType == 4) col *= vec3(1.0 - uFadeIntensity);
          }

          gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
        }
      `,
      depthTest: false,
      depthWrite: false,
    });

    const quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), this.material);
    this.quadScene.add(quad);
  }

  resize(width: number, height: number): void {
    this.target.setSize(Math.max(1, width), Math.max(1, height));
  }

  render(renderer: THREE.WebGLRenderer, scene: THREE.Scene, camera: THREE.Camera): void {
    if (!this.settings.enabled) {
      renderer.setRenderTarget(null);
      renderer.render(scene, camera);
      this.lastSceneDrawCalls = renderer.info.render.calls;
      this.lastSceneTriangles = renderer.info.render.triangles;
      return;
    }

    renderer.setRenderTarget(this.target);
    renderer.render(scene, camera);
    this.lastSceneDrawCalls = renderer.info.render.calls;
    this.lastSceneTriangles = renderer.info.render.triangles;

    this.material.uniforms.uExposure.value = this.settings.exposure;
    this.material.uniforms.uContrast.value = this.settings.contrast;
    this.material.uniforms.uSaturation.value = this.settings.saturation;
    this.material.uniforms.uVignette.value = this.settings.vignette;
    this.material.uniforms.uBw.value = this.settings.bwMode ? 1 : 0;
    this.material.uniforms.uFadeType.value = this.settings.fadeType;
    this.material.uniforms.uFadeIntensity.value = this.settings.fadeIntensity;

    renderer.setRenderTarget(null);
    renderer.render(this.quadScene, this.quadCam);
  }

  dispose(): void {
    this.target.dispose();
    this.material.dispose();
    this.quadScene.traverse((obj) => {
      if (obj instanceof THREE.Mesh) obj.geometry.dispose();
    });
  }
}
