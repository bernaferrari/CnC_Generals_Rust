// RTS camera controller matching C&C Generals: Zero Hour feel, plus a
// free-orbit / turntable mode for the W3D Model Lab.

import * as THREE from 'three';
import type { WireCameraCommands } from '../protocol/types.ts';

export interface CameraBounds {
  minX: number;
  maxX: number;
  minZ: number;
  maxZ: number;
}

export class RtsCameraController {
  readonly camera: THREE.PerspectiveCamera;
  readonly target = new THREE.Vector3(480, 24, 480);

  yaw = 0.0; // radians, 0 looks toward -Z from +Z
  pitch = 0.72; // radians above horizontal (approx 41 deg classic Generals pitch)
  distance = 285;
  fov = 38;
  minDistance = 45;
  maxDistance = 950;
  minPitch = 0.22;
  maxPitch = 1.42;

  freeCam = false;
  turntableMode = false;
  turntableSpin = true;

  rmbScrolling = false;
  rmbAnchorScreen: [number, number] | null = null;

  private bounds: CameraBounds = { minX: -200, maxX: 2500, minZ: -200, maxZ: 2500 };
  private sampleHeight: (x: number, z: number) => number = () => 0;
  private shakeTime = 0;
  private shakeDuration = 0;
  private shakeAmplitude = 0;
  private keys = new Set<string>();
  private lastRmbPos: [number, number] | null = null;
  private midDragging = false;
  private lastMidPos: [number, number] | null = null;
  private orbitDragging = false;
  private lastOrbitPos: [number, number] | null = null;
  private readonly raycaster = new THREE.Raycaster();

  constructor(camera: THREE.PerspectiveCamera) {
    this.camera = camera;
    this.camera.fov = this.fov;
    this.camera.near = 2;
    this.camera.far = 4500;
    this.camera.updateProjectionMatrix();
    this.syncCamera();
  }

  configureWorld(bounds: CameraBounds, sampleHeight: (x: number, z: number) => number, focus?: [number, number, number] | null): void {
    this.bounds = bounds;
    this.sampleHeight = sampleHeight;
    if (focus) {
      this.focusAt(focus[0], focus[2]);
    } else {
      this.focusAt((bounds.minX + bounds.maxX) * 0.5, (bounds.minZ + bounds.maxZ) * 0.5);
    }
  }

  focusAt(x: number, z: number): void {
    const cx = Math.max(this.bounds.minX, Math.min(this.bounds.maxX, x));
    const cz = Math.max(this.bounds.minZ, Math.min(this.bounds.maxZ, z));
    this.target.set(cx, this.sampleHeight(cx, cz), cz);
    this.syncCamera();
  }

  resetCamera(defaultPos?: [number, number, number] | null): void {
    this.yaw = 0;
    this.pitch = 0.72;
    this.distance = 285;
    if (defaultPos) {
      this.focusAt(defaultPos[0], defaultPos[2]);
    } else {
      this.focusAt((this.bounds.minX + this.bounds.maxX) * 0.5, (this.bounds.minZ + this.bounds.maxZ) * 0.5);
    }
  }

  setFov(fov: number): void {
    this.fov = Math.max(20, Math.min(90, fov));
    this.camera.fov = this.fov;
    this.camera.updateProjectionMatrix();
  }

  setKeyDown(code: string): void {
    this.keys.add(code);
  }

  setKeyUp(code: string): void {
    this.keys.delete(code);
  }

  clearKeys(): void {
    this.keys.clear();
  }

  startRmbScroll(x: number, y: number): void {
    this.rmbScrolling = true;
    this.rmbAnchorScreen = [x, y];
    this.lastRmbPos = [x, y];
  }

  moveRmbScroll(x: number, y: number): void {
    if (!this.rmbScrolling || !this.lastRmbPos) return;
    const dx = x - this.lastRmbPos[0];
    const dy = y - this.lastRmbPos[1];
    this.lastRmbPos = [x, y];
    if (this.turntableMode) {
      this.yaw -= dx * 0.008;
      this.pitch = Math.max(0.08, Math.min(1.48, this.pitch + dy * 0.007));
      return;
    }
    const panScale = this.distance * 0.0018;
    const right = new THREE.Vector3(Math.cos(this.yaw), 0, -Math.sin(this.yaw));
    const forward = new THREE.Vector3(-Math.sin(this.yaw), 0, -Math.cos(this.yaw));
    this.target.addScaledVector(right, -dx * panScale);
    this.target.addScaledVector(forward, dy * panScale);
    this.clampTarget();
  }

  endRmbScroll(): void {
    this.rmbScrolling = false;
    this.rmbAnchorScreen = null;
    this.lastRmbPos = null;
  }

  startMidOrbit(x: number, y: number): void {
    this.midDragging = true;
    this.lastMidPos = [x, y];
  }

  moveMidOrbit(x: number, y: number): void {
    if (!this.midDragging || !this.lastMidPos) return;
    const dx = x - this.lastMidPos[0];
    const dy = y - this.lastMidPos[1];
    this.lastMidPos = [x, y];
    this.yaw -= dx * 0.006;
    this.pitch = Math.max(this.minPitch, Math.min(this.maxPitch, this.pitch + dy * 0.005));
  }

  endMidOrbit(): void {
    this.midDragging = false;
    this.lastMidPos = null;
  }

  startTurntableOrbit(x: number, y: number): void {
    this.orbitDragging = true;
    this.lastOrbitPos = [x, y];
  }

  moveTurntableOrbit(x: number, y: number): void {
    if (!this.orbitDragging || !this.lastOrbitPos) return;
    const dx = x - this.lastOrbitPos[0];
    const dy = y - this.lastOrbitPos[1];
    this.lastOrbitPos = [x, y];
    this.yaw -= dx * 0.009;
    this.pitch = Math.max(0.05, Math.min(1.5, this.pitch + dy * 0.008));
  }

  endTurntableOrbit(): void {
    this.orbitDragging = false;
    this.lastOrbitPos = null;
  }

  zoom(deltaY: number): void {
    const factor = deltaY > 0 ? 1.1 : 0.9;
    if (this.turntableMode) {
      this.distance = Math.max(8, Math.min(500, this.distance * factor));
    } else {
      this.distance = Math.max(this.minDistance, Math.min(this.maxDistance, this.distance * factor));
    }
  }

  applyCommands(cmds: WireCameraCommands): void {
    if (cmds.shakers.length > 0) {
      for (const s of cmds.shakers) {
        if (s.amplitude > this.shakeAmplitude) {
          this.shakeAmplitude = Math.min(12, s.amplitude * 2.5);
          this.shakeDuration = Math.max(0.15, s.duration);
          this.shakeTime = 0;
        }
      }
    }
  }

  private clampTarget(): void {
    if (this.freeCam || this.turntableMode) return;
    this.target.x = Math.max(this.bounds.minX, Math.min(this.bounds.maxX, this.target.x));
    this.target.z = Math.max(this.bounds.minZ, Math.min(this.bounds.maxZ, this.target.z));
    this.target.y = this.sampleHeight(this.target.x, this.target.z);
  }

  update(dt: number): void {
    if (this.turntableMode) {
      if (this.turntableSpin && !this.orbitDragging) {
        this.yaw += dt * 0.55;
      }
      this.syncCamera();
      return;
    }

    const panSpeed = this.distance * 1.15 * dt;
    const rotSpeed = 1.6 * dt;
    const right = new THREE.Vector3(Math.cos(this.yaw), 0, -Math.sin(this.yaw));
    const forward = new THREE.Vector3(-Math.sin(this.yaw), 0, -Math.cos(this.yaw));

    if (this.keys.has('KeyW') || this.keys.has('ArrowUp')) {
      this.target.addScaledVector(forward, panSpeed);
    }
    if (this.keys.has('KeyS') || this.keys.has('ArrowDown')) {
      this.target.addScaledVector(forward, -panSpeed);
    }
    if (this.keys.has('KeyA') || this.keys.has('ArrowLeft')) {
      this.target.addScaledVector(right, -panSpeed);
    }
    if (this.keys.has('KeyD') || this.keys.has('ArrowRight')) {
      this.target.addScaledVector(right, panSpeed);
    }
    if (this.keys.has('KeyQ')) {
      this.yaw += rotSpeed;
    }
    if (this.keys.has('KeyE')) {
      this.yaw -= rotSpeed;
    }

    this.clampTarget();

    if (this.shakeDuration > 0) {
      this.shakeTime += dt;
      if (this.shakeTime >= this.shakeDuration) {
        this.shakeDuration = 0;
        this.shakeAmplitude = 0;
      }
    }

    this.syncCamera();
  }

  syncCamera(): void {
    const cosP = Math.cos(this.pitch);
    const sinP = Math.sin(this.pitch);
    const ox = Math.sin(this.yaw) * cosP * this.distance;
    const oy = sinP * this.distance;
    const oz = Math.cos(this.yaw) * cosP * this.distance;

    let sx = 0;
    let sy = 0;
    let sz = 0;
    if (this.shakeDuration > 0) {
      const fade = 1 - this.shakeTime / this.shakeDuration;
      const amp = this.shakeAmplitude * fade;
      sx = (Math.sin(this.shakeTime * 57) * 0.6 + Math.cos(this.shakeTime * 31) * 0.4) * amp;
      sy = Math.sin(this.shakeTime * 43) * amp * 0.5;
      sz = Math.cos(this.shakeTime * 49) * amp;
    }

    const camX = this.target.x + ox + sx;
    let camY = this.target.y + oy + sy;
    const camZ = this.target.z + oz + sz;
    if (!this.turntableMode) {
      const groundAtCam = this.sampleHeight(camX, camZ);
      camY = Math.max(camY, groundAtCam + 12);
    }
    this.camera.position.set(camX, camY, camZ);
    this.camera.lookAt(this.target.x + sx * 0.25, this.target.y + sy * 0.25, this.target.z + sz * 0.25);
    this.camera.updateMatrixWorld();
  }

  /** Project the four screen corners onto the ground plane for the minimap frustum quad. */
  getGroundFrustumCorners(groundY: number): [number, number][] {
    const corners: [number, number][] = [
      [-1, 1],
      [1, 1],
      [1, -1],
      [-1, -1],
    ];
    const plane = new THREE.Plane(new THREE.Vector3(0, 1, 0), -groundY);
    const hit = new THREE.Vector3();
    const out: [number, number][] = [];
    for (const [nx, ny] of corners) {
      this.raycaster.setFromCamera(new THREE.Vector2(nx, ny), this.camera);
      if (this.raycaster.ray.intersectPlane(plane, hit)) {
        out.push([hit.x, hit.z]);
      }
    }
    return out;
  }
}
