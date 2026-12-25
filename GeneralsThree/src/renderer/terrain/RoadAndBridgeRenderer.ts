// Terrain-conforming road strips (supporting both C++ Z-up and Y-up segments),
// real retail W3D arch bridge meshes (`CBWBrdgeArc` etc.), and scorch/crater decals.

import * as THREE from 'three';
import type { WireWorld } from '../../protocol/types.ts';
import type { TextureCache } from '../../assets/TextureCache.ts';
import type { InstancedW3DHandle, W3DModelCache } from '../../assets/W3DModelCache.ts';

function normalizeRoadPoint(pt: [number, number, number], other: [number, number, number]): [number, number, number] {
  // Older bridge builds emitted raw C++ Z-up `[x, y, 0]`; convert to Y-up `[x, 0, y]`.
  if (pt[2] === 0 && other[2] === 0 && (Math.abs(pt[1]) > 50 || Math.abs(other[1]) > 50)) {
    return [pt[0], 0, pt[1]];
  }
  return pt;
}

function parseBridgeModelKey(templateName: string): string | null {
  if (!templateName) return null;
  if (templateName.startsWith('AUTHBR\x1F')) {
    const parts = templateName.split('\x1F');
    const candidate = parts[2]?.trim();
    if (candidate) return candidate;
  }
  return null;
}

function parseBridgeTowerKeys(templateName: string): (string | null)[] {
  if (!templateName || !templateName.startsWith('AUTHBR\x1F')) return [];
  const parts = templateName.split('\x1F');
  return parts.slice(4, 8).map((p) => {
    const t = p?.trim();
    return t && !/^\d+$/.test(t) ? t : null;
  });
}

export class RoadAndBridgeRenderer {
  readonly group = new THREE.Group();
  private disposables: { dispose: () => void }[] = [];
  private bridgeHandles: InstancedW3DHandle[] = [];
  private buildToken = 0;

  constructor(
    private readonly textures: TextureCache,
    private readonly modelCache: W3DModelCache,
  ) {
    this.group.name = 'roads-bridges-scorches';
  }

  build(world: WireWorld, sampleHeight: (x: number, z: number) => number, isLiveAssets = false): void {
    this.clear();
    const token = ++this.buildToken;

    // Cache one fallback asphalt texture across all roads instead of allocating per segment.
    let sharedAsphalt: THREE.CanvasTexture | null = null;
    const getFallbackAsphalt = (): THREE.CanvasTexture => {
      if (!sharedAsphalt) {
        sharedAsphalt = this.createAsphaltTexture();
        this.disposables.push(sharedAsphalt);
      }
      return sharedAsphalt;
    };

    // Roads (all 112 retail snowy dirt roads on Lone Eagle, etc.)
    const roadMatByTex = new Map<string, THREE.MeshStandardMaterial>();
    for (const seg of world.roadSegments) {
      const fromPt = normalizeRoadPoint(seg.from, seg.to);
      const toPt = normalizeRoadPoint(seg.to, seg.from);
      const dx = toPt[0] - fromPt[0];
      const dz = toPt[2] - fromPt[2];
      const len = Math.hypot(dx, dz);
      if (len < 1) continue;
      const steps = Math.max(4, Math.min(48, Math.ceil(len / 14)));
      const halfW = Math.max(4, seg.width * 0.5);
      const nx = (-dz / len) * halfW;
      const nz = (dx / len) * halfW;

      const pos = new Float32Array((steps + 1) * 2 * 3);
      const uv = new Float32Array((steps + 1) * 2 * 2);
      const idx = new Uint32Array(steps * 6);
      for (let i = 0; i <= steps; i++) {
        const t = i / steps;
        const cx = fromPt[0] + dx * t;
        const cz = fromPt[2] + dz * t;
        const lx = cx + nx;
        const lz = cz + nz;
        const rx = cx - nx;
        const rz = cz - nz;
        const ly = sampleHeight(lx, lz) + 0.55;
        const ry = sampleHeight(rx, rz) + 0.55;

        pos[i * 6] = lx;
        pos[i * 6 + 1] = ly;
        pos[i * 6 + 2] = lz;
        pos[i * 6 + 3] = rx;
        pos[i * 6 + 4] = ry;
        pos[i * 6 + 5] = rz;

        // Retail C&C Generals road atlases (e.g. TRDirtRoad5.tga) place the straight
        // tileable road strip across the top band (`v = 0.02..0.31`, running horizontally
        // along `u`), with curve/junction sprites below it. Map length -> U, width -> V.
        const uCoord = (t * len) / Math.max(24, seg.width * 2.2);
        uv[i * 4] = uCoord;
        uv[i * 4 + 1] = 0.02;
        uv[i * 4 + 2] = uCoord;
        uv[i * 4 + 3] = 0.30;
      }
      let p = 0;
      for (let i = 0; i < steps; i++) {
        const a = i * 2;
        const b = a + 1;
        const c = a + 2;
        const d = a + 3;
        idx[p++] = a;
        idx[p++] = c;
        idx[p++] = b;
        idx[p++] = b;
        idx[p++] = c;
        idx[p++] = d;
      }

      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(pos, 3));
      geo.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
      geo.setIndex(new THREE.BufferAttribute(idx, 1));
      geo.computeVertexNormals();

      const matKey = (seg.textureName ?? '__fallback__').toLowerCase();
      let mat = roadMatByTex.get(matKey);
      if (!mat) {
        mat = new THREE.MeshStandardMaterial({
          map: getFallbackAsphalt(),
          color: 0xb8bcc2,
          roughness: 0.9,
          metalness: 0.04,
          polygonOffset: true,
          polygonOffsetFactor: -1,
          polygonOffsetUnits: -2,
          side: THREE.DoubleSide,
        });
        roadMatByTex.set(matKey, mat);
        this.disposables.push(mat);

        if (isLiveAssets && seg.textureName) {
          const targetMat = mat;
          void this.textures.load(seg.textureName, { repeat: true, srgb: true }).then((tex) => {
            if (token !== this.buildToken || !tex) return;
            const cloned = tex.clone();
            cloned.wrapS = THREE.RepeatWrapping;
            cloned.wrapT = THREE.ClampToEdgeWrapping;
            cloned.needsUpdate = true;
            targetMat.map = cloned;
            targetMat.color.setHex(0xffffff);
            targetMat.transparent = true;
            targetMat.alphaTest = 0.08;
            targetMat.needsUpdate = true;
            this.disposables.push(cloned);
          });
        }
      }

      const mesh = new THREE.Mesh(geo, mat);
      mesh.receiveShadow = true;
      this.group.add(mesh);
      this.disposables.push(geo);
    }

    // Bridges (upgrade to real retail W3D arch bridges when available!)
    for (const b of world.bridgeSegments) {
      const dx = b.end[0] - b.start[0];
      const dy = b.end[1] - b.start[1];
      const dz = b.end[2] - b.start[2];
      const len = Math.hypot(dx, dz);
      if (len < 2) continue;

      const midX = (b.start[0] + b.end[0]) * 0.5;
      const midZ = (b.start[2] + b.end[2]) * 0.5;
      const deckY = Math.max(b.start[1], b.end[1], sampleHeight(b.start[0], b.start[2]));
      const yaw = -Math.atan2(dz, dx);

      // Fallback bridge deck shown immediately (and replaced once retail W3D loads).
      const bridgeContainer = new THREE.Group();
      bridgeContainer.position.set(midX, deckY, midZ);
      bridgeContainer.rotation.y = yaw;
      this.group.add(bridgeContainer);

      const fallbackGroup = new THREE.Group();
      const geo = new THREE.BoxGeometry(len, 3.2, Math.max(10, b.width));
      const mat = new THREE.MeshStandardMaterial({
        color: 0x707780,
        roughness: 0.78,
        metalness: 0.18,
      });
      const deck = new THREE.Mesh(geo, mat);
      deck.position.y = 1.6;
      deck.rotation.z = Math.atan2(dy, len);
      deck.castShadow = true;
      deck.receiveShadow = true;
      fallbackGroup.add(deck);

      const railGeo = new THREE.BoxGeometry(len, 2.2, 1.3);
      const railMat = new THREE.MeshStandardMaterial({ color: 0x454d58, roughness: 0.65, metalness: 0.35 });
      for (const side of [-1, 1]) {
        const rail = new THREE.Mesh(railGeo, railMat);
        rail.position.set(0, 2.4, side * (Math.max(10, b.width) * 0.5 - 0.8));
        deck.add(rail);
      }
      bridgeContainer.add(fallbackGroup);
      this.disposables.push(geo, mat, railGeo, railMat);

      const w3dKey = parseBridgeModelKey(b.templateName);
      if (isLiveAssets && w3dKey) {
        void this.modelCache.instantiate(w3dKey, [0.82, 0.82, 0.82, 1], true).then((handle) => {
          if (!handle) return;
          if (token !== this.buildToken) {
            handle.dispose();
            return;
          }
          // Fit the retail W3D bridge span cleanly across `b.start -> b.end`.
          const box = new THREE.Box3().setFromObject(handle.root);
          const size = new THREE.Vector3();
          const center = new THREE.Vector3();
          box.getSize(size);
          box.getCenter(center);

          if (size.x > 1 && size.z > 1) {
            const scaleX = len / size.x;
            const scaleZ = Math.max(10, b.width) / size.z;
            const scaleY = (scaleX + scaleZ) * 0.5;
            handle.root.scale.set(scaleX, scaleY, scaleZ);
            handle.root.position.set(-center.x * scaleX, -box.min.y * scaleY - size.y * scaleY * 0.52, -center.z * scaleZ);
          }
          bridgeContainer.remove(fallbackGroup);
          bridgeContainer.add(handle.root);
          this.bridgeHandles.push(handle);
        });
      }

      // Optional corner bridge towers (e.g. `EuropeanTowerBridge01` resolved via template_models).
      const towerKeys = parseBridgeTowerKeys(b.templateName);
      if (isLiveAssets && towerKeys.some(Boolean)) {
        const halfLen = len * 0.5;
        const halfW = Math.max(10, b.width) * 0.5;
        const corners: [number, number][] = [
          [-halfLen, -halfW],
          [-halfLen, halfW],
          [halfLen, -halfW],
          [halfLen, halfW],
        ];
        towerKeys.forEach((towerKey, ci) => {
          if (!towerKey || ci >= corners.length) return;
          const [cx, cz] = corners[ci];
          void this.modelCache.instantiate(towerKey, [0.85, 0.85, 0.85, 1], true).then((tower) => {
            if (!tower) return;
            if (token !== this.buildToken) {
              tower.dispose();
              return;
            }
            tower.root.position.set(cx, 0, cz);
            bridgeContainer.add(tower.root);
            this.bridgeHandles.push(tower);
          });
        });
      }
    }

    // Authored scorches / crater decals
    if (world.authoredScorches.length > 0) {
      const scorchTex = this.createScorchTexture();
      this.disposables.push(scorchTex);
      const mat = new THREE.MeshBasicMaterial({
        map: scorchTex,
        transparent: true,
        depthWrite: false,
        polygonOffset: true,
        polygonOffsetFactor: -2,
        polygonOffsetUnits: -3,
        opacity: 0.72,
      });
      this.disposables.push(mat);

      for (const sc of world.authoredScorches) {
        const r = Math.max(4, sc.radius);
        const geo = new THREE.PlaneGeometry(r * 2, r * 2);
        geo.rotateX(-Math.PI / 2);
        const mesh = new THREE.Mesh(geo, mat);
        mesh.position.set(sc.location[0], sampleHeight(sc.location[0], sc.location[2]) + 0.65, sc.location[2]);
        this.group.add(mesh);
        this.disposables.push(geo);
      }
    }
  }

  private createAsphaltTexture(): THREE.CanvasTexture {
    const size = 128;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d')!;
    ctx.fillStyle = '#5c5f63';
    ctx.fillRect(0, 0, size, size);
    for (let i = 0; i < 900; i++) {
      const x = (i * 73) % size;
      const y = (i * 41) % size;
      const v = 76 + ((i * 19) % 34);
      ctx.fillStyle = `rgb(${v},${v},${v + 2})`;
      ctx.fillRect(x, y, 2, 2);
    }
    ctx.fillStyle = 'rgba(130, 114, 88, 0.72)';
    ctx.fillRect(0, 0, 10, size);
    ctx.fillRect(size - 10, 0, 10, size);
    ctx.fillStyle = 'rgba(225, 198, 112, 0.78)';
    ctx.fillRect(size / 2 - 2, 16, 4, 34);
    ctx.fillRect(size / 2 - 2, 78, 4, 34);
    const tex = new THREE.CanvasTexture(canvas);
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.wrapS = THREE.ClampToEdgeWrapping;
    tex.wrapT = THREE.RepeatWrapping;
    tex.needsUpdate = true;
    return tex;
  }

  private createScorchTexture(): THREE.CanvasTexture {
    const size = 128;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d')!;
    const grad = ctx.createRadialGradient(size / 2, size / 2, 4, size / 2, size / 2, size / 2);
    grad.addColorStop(0, 'rgba(12, 10, 8, 0.92)');
    grad.addColorStop(0.5, 'rgba(28, 22, 16, 0.6)');
    grad.addColorStop(1, 'rgba(30, 24, 18, 0)');
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, size, size);
    const tex = new THREE.CanvasTexture(canvas);
    tex.needsUpdate = true;
    return tex;
  }

  clear(): void {
    this.buildToken++;
    while (this.group.children.length > 0) {
      this.group.remove(this.group.children[0]);
    }
    for (const h of this.bridgeHandles) h.dispose();
    this.bridgeHandles = [];
    for (const d of this.disposables) d.dispose();
    this.disposables = [];
  }

  dispose(): void {
    this.clear();
  }
}
