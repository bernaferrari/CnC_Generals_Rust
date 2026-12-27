// Terrain-conforming road strips (supporting both C++ Z-up and Y-up segments),
// real retail W3D arch bridge meshes (`CBWBrdgeArc` etc.), and scorch/crater decals.

import * as THREE from 'three';
import type { WireWorld } from '../../protocol/types.ts';
import type { TextureCache } from '../../assets/TextureCache.ts';
import type { InstancedW3DHandle, W3DModelCache } from '../../assets/W3DModelCache.ts';
import { projectShroud } from '../fow/ProjectedShroud.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import { GroundDecals, roadGeometry, type Diagonal } from './RoadSurface.ts';

function parseBridgeModelKey(templateName: string): string | null {
  if (!templateName) return null;
  if (templateName.startsWith('AUTHBR\x1F')) {
    const parts = templateName.split('\x1F');
    const candidate = parts[2]?.trim();
    if (candidate) return candidate;
  }
  return null;
}

export function parseBridgeTowerKeys(templateName: string, snow: boolean): (string | null)[] {
  if (!templateName || !templateName.startsWith('AUTHBR\x1F')) return [];
  const parts = templateName.split('\x1F');
  return parts.slice(4, 8).map((p) => {
    const t = p?.trim();
    if (!t || /^\d+$/.test(t)) return null;
    // AUTHBR contains ObjectReskin template names. The bridge's asset
    // endpoint indexes W3D filenames and cannot resolve those directly.
    let model;
    if (/^EuropeanTowerBridge01$/i.test(t)) model = 'CBBArcp01';
    else if (/^IndustrialBridgeTower01$/i.test(t)) model = 'CBBIn01';
    else if (/^BridgeTowerConcrete(Left|Right)0[12]$/i.test(t)) model = 'CBBStpL01';
    else return t;
    return snow || /snow/i.test(parts[1]) ? model + '_s' : model;
  });
}

interface BridgeDamage {
  index: number;
  state: 'normal' | 'damaged' | 'reallyDamaged' | 'rubble';
  modelKey?: string;
}

export class RoadAndBridgeRenderer {
  readonly group = new THREE.Group();
  private disposables: { dispose: () => void }[] = [];
  private bridgeHandles: InstancedW3DHandle[] = [];
  private buildToken = 0;
  private readonly spans = new Map<number, (damage?: BridgeDamage) => void>();

  updateBridges(states?: readonly BridgeDamage[]): void {
    for (const [index, show] of this.spans) show(states?.find(d => d.index === index));
  }

  constructor(
    private readonly textures: TextureCache,
    private readonly modelCache: W3DModelCache,
    private readonly fow: FowSystem,
  ) {
    this.group.name = 'roads-bridges-scorches';
  }

  build(world: WireWorld, sampleHeight: (x: number, z: number) => number, isLiveAssets = false, flipped?: Diagonal): void {
    this.clear();
    const token = ++this.buildToken;

    const scale = Math.max(1, world.heightmap?.scale ?? 10);
    const byTexture = new Map<string, typeof world.roadSegments>();
    for (const road of world.roadSegments) {
      const key = (road.textureName || '__asphalt__').toLowerCase();
      const batch = byTexture.get(key) ?? [];
      batch.push(road);
      byTexture.set(key, batch);
    }
    for (const roads of byTexture.values()) {
      const geo = roadGeometry(roads, scale, sampleHeight, flipped);
      const fallback = this.createRoadTexture(/dirt|path/i.test(roads[0].templateName));
      const mat = new THREE.MeshStandardMaterial({
        map: fallback,
        roughness: 0.95,
        transparent: true,
        depthWrite: false,
        polygonOffset: true,
        polygonOffsetFactor: -1,
        polygonOffsetUnits: -2,
      });
      projectShroud(mat, this.fow);
      const mesh = new THREE.Mesh(geo, mat);
      mesh.receiveShadow = true;
      this.group.add(mesh);
      this.disposables.push(fallback, mat, geo);
      const texture = roads[0].textureName;
      if (isLiveAssets && texture) {
        void this.textures.load(texture, { repeat: true, srgb: true }).then((tex) => {
          if (token !== this.buildToken || !tex) return;
          mat.map = tex;
          mat.needsUpdate = true;
        });
      }
    }

    for (const [index, b] of world.bridgeSegments.entries()) {
      const dx = b.end[0] - b.start[0];
      const dy = b.end[1] - b.start[1];
      const dz = b.end[2] - b.start[2];
      const len = Math.hypot(dx, dy, dz);
      if (len < 2) continue;

      const midX = (b.start[0] + b.end[0]) * 0.5;
      const midZ = (b.start[2] + b.end[2]) * 0.5;
      const deckY = (b.start[1] + b.end[1]) * 0.5;
      const yaw = -Math.atan2(dz, dx);

      // Fallback bridge deck shown immediately (and replaced once retail W3D loads).
      const bridgeContainer = new THREE.Group();
      bridgeContainer.position.set(midX, deckY, midZ);
      bridgeContainer.rotation.set(0, yaw, Math.atan2(dy, Math.hypot(dx, dz)), 'YXZ');
      this.group.add(bridgeContainer);

      const fallbackGroup = new THREE.Group();
      const geo = new THREE.BoxGeometry(len, 3.2, Math.max(10, b.width));
      const mat = new THREE.MeshStandardMaterial({
        color: 0x707780,
        roughness: 0.78,
        metalness: 0.18,
      });
      projectShroud(mat, this.fow);
      const deck = new THREE.Mesh(geo, mat);
      deck.position.y = -1.4;
      deck.castShadow = true;
      deck.receiveShadow = true;
      fallbackGroup.add(deck);

      const railGeo = new THREE.BoxGeometry(len, 1.1, 1.4);
      const posts = Math.max(3, Math.ceil(len / 18));
      const postGeo = new THREE.BoxGeometry(1.6, 4, 1.6);
      const railMat = new THREE.MeshStandardMaterial({ color: 0x454d58, roughness: 0.65, metalness: 0.35 });
      projectShroud(railMat, this.fow);
      for (const side of [-1, 1]) {
        const rail = new THREE.Mesh(railGeo, railMat);
        const edge = side * (Math.max(10, b.width) * 0.5 - 0.8);
        rail.position.set(0, 5.5, edge);
        rail.castShadow = true;
        deck.add(rail);
        const supports = new THREE.InstancedMesh(postGeo, railMat, posts + 1);
        for (let i = 0; i <= posts; i++) {
          supports.setMatrixAt(i, new THREE.Matrix4().makeTranslation((len - 2) * (i / posts - 0.5), 3.5, edge));
        }
        supports.castShadow = true;
        this.disposables.push(supports);
        deck.add(supports);
      }
      bridgeContainer.add(fallbackGroup);
      this.disposables.push(geo, mat, railGeo, railMat, postGeo);

      // Retain loaded variants for instant repair / replay seeks. An
      // asynchronous response never supersedes a newer damage state.
      const pristine = parseBridgeModelKey(b.templateName);
      const variants = new Map<string, InstancedW3DHandle | null>();
      const baseColors = new Map<THREE.MeshStandardMaterial, THREE.Color>();
      let desired: BridgeDamage | undefined;
      let request = '';
      const show = (damage?: BridgeDamage, force = false) => {
        const state = damage?.state ?? 'normal';
        const variant = state === 'normal' ? undefined : damage?.modelKey;
        const key = variant || pristine;
        const next = state + ':' + key;
        if (!force && request === next) return;
        request = next;
        desired = damage;
        const exact = variant && variants.get(variant);
        const active = exact || (pristine && variants.get(pristine));
        const broken = !exact && state === 'rubble';
        fallbackGroup.visible = !active && !broken;
        for (const h of variants.values()) {
          if (h) h.root.visible = !broken && h === active;
        }
        const tint = exact || state === 'normal' ? 1 : state === 'damaged' ? 0.68 : 0.35;
        for (const m of active ? active.materials : [mat, railMat]) {
          if (!baseColors.has(m)) baseColors.set(m, m.color.clone());
          m.color.copy(baseColors.get(m)!).multiplyScalar(tint);
        }
        if (!key || !isLiveAssets || variants.has(key)) return;
        variants.set(key, null);
        void this.modelCache.instantiate(key, [0.82, 0.82, 0.82, 1], true).then((handle) => {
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
            // The W3D pivot is the road surface. Centering its full-height
            // bounding box lifts the buried foundations out of the river.
            const scaleY = Number(b.templateName.split('\x1F')[3]) || 1;
            handle.root.scale.set(scaleX, scaleY, scaleZ);
            handle.root.position.set(-center.x * scaleX, 0, -center.z * scaleZ);
          }
          variants.set(key, handle);
          for (const material of handle.materials) projectShroud(material, this.fow);
          bridgeContainer.add(handle.root);
          this.bridgeHandles.push(handle);
          show(desired, true);
        });
      };
      this.spans.set(index, show);
      show();

      const towerKeys = parseBridgeTowerKeys(b.templateName, world.isSnow);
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
            for (const material of tower.materials) projectShroud(material, this.fow);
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

      const decals = new GroundDecals(scale, sampleHeight, flipped);
      for (const sc of world.authoredScorches) {
        const r = Math.max(4, sc.radius);
        const [x, , z] = sc.location;
        decals.add([
          { x: x - r, z: z + r, u: 0, v: 0 }, { x: x + r, z: z + r, u: 1, v: 0 },
          { x: x + r, z: z - r, u: 1, v: 1 }, { x: x - r, z: z - r, u: 0, v: 1 },
        ]);
      }
      const geo = decals.geometry();
      this.group.add(new THREE.Mesh(geo, mat));
      this.disposables.push(geo);
    }
  }

  private createRoadTexture(dirt: boolean): THREE.CanvasTexture {
    // Same horizontal strip and UV origin as the retail roads. Keep the
    // shoulders translucent while the atlas streams and in offline scenes.
    const size = 256;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d')!;
    const center = 85 / 512 * size;
    const stripe = ctx.createLinearGradient(0, center - 32, 0, center + 32);
    const surface = dirt ? '#8c7458' : '#626469';
    stripe.addColorStop(0, 'transparent');
    stripe.addColorStop(0.14, surface);
    stripe.addColorStop(0.86, surface);
    stripe.addColorStop(1, 'transparent');
    ctx.fillStyle = stripe;
    ctx.fillRect(0, center - 32, size, 64);
    ctx.globalCompositeOperation = 'source-atop';
    for (let i = 0; i < 1800; i++) {
      const x = (i * 73) % size;
      const y = (i * 41 + Math.floor(i / size) * 17) % 64;
      ctx.fillStyle = i % 3 ? '#16181b22' : '#dbddd82b';
      ctx.fillRect(x, center - 32 + y, 2, 1);
    }
    ctx.fillStyle = dirt ? '#30261380' : '#d5d3ba99';
    for (const side of [-1, 1]) ctx.fillRect(0, center + side * (dirt ? 10 : 19), size, dirt ? 4 : 1);
    if (!dirt) {
      ctx.fillStyle = '#d6b160';
      for (let i = 0; i < size; i += 64) ctx.fillRect(i, center - 0.75, 32, 1.5);
    }
    // Match the T and four-way atlas patches while retail art is loading.
    ctx.globalCompositeOperation = 'source-over';
    const junction = (y: number, fourWay: boolean) => {
      ctx.save();
      ctx.translate(425 / 512 * size, y / 512 * size);
      ctx.drawImage(canvas, 0, center - 32, 70, 64, fourWay ? -35 : 0, -32, 70, 64);
      ctx.rotate(Math.PI * 0.5);
      ctx.drawImage(canvas, 0, center - 32, 70, 64, -35, -32, 70, 64);
      ctx.restore();
    };
    junction(255, false);
    junction(425, true);
    const tex = new THREE.CanvasTexture(canvas);
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.wrapS = THREE.RepeatWrapping;
    tex.flipY = false;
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
    this.spans.clear();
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
