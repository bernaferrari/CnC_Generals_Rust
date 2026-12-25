import { BuildingSurfaces } from './BuildingSurfaces.ts';
// W3D model loader & Three.js scene-graph builder with HTree pivots, HLOD
// sub-object attachments, house-color tinting, UV scrolling, and crisp
// procedural fallback silhouettes for offline/loading states.

import * as THREE from 'three';
import { damageBase, damageModel } from './DamageModels.ts';
import { infantryPose } from './InfantryPose.ts';
import { buildFallbackParts, type FallbackPart } from './FallbackModel.ts';
import {
  decodeFloat32,
  decodeUint16,
  decodeUint32,
  type WireObject,
  type WireW3DAnimation,
  type WireW3DModel,
} from '../protocol/types.ts';
import type { EngineClient } from '../protocol/EngineClient.ts';
import type { TextureCache } from './TextureCache.ts';

export interface AnimatedUvEntry {
  texture: THREE.Texture;
  uPerSec: number;
  vPerSec: number;
}

export interface InstancedW3DHandle {
  root: THREE.Group;
  modelName: string;
  pivotNodes: THREE.Object3D[];
  pivotByName: Map<string, THREE.Object3D>;
  turretPivot: THREE.Object3D | null;
  turretPitchPivot: THREE.Object3D | null;
  altTurretPivot: THREE.Object3D | null;
  radarPivot: THREE.Object3D | null;
  rotorPivots: THREE.Object3D[];
  meshesByName: Map<string, THREE.Mesh[]>;
  uvAnimations: AnimatedUvEntry[];
  materials: THREE.MeshStandardMaterial[];
  isFallback: boolean;
  wireModel: WireW3DModel | null;
  applyStride?: (stride: number) => void;
  resolveAnimation?: (name: string) => { index: number; anim: WireW3DAnimation } | undefined;
  restorePose?: () => void;
  applyAnimation: (animIndex: number, timeSeconds: number, loop?: boolean) => void;
  dispose: () => void;
}

interface MotionBank {
  clips: { index: number; anim: WireW3DAnimation; mats: Float32Array }[];
  requested: Set<string>;
}

export class W3DModelCache {
  readonly surfaces = new BuildingSurfaces();
  private readonly client: EngineClient;
  private readonly textures: TextureCache;
  private readonly rawCache = new Map<string, Promise<WireW3DModel | null>>();
  private readonly fallbackCache = new Map<string, FallbackPart[]>();
  private readonly geometryCache = new Map<WireW3DModel, THREE.BufferGeometry[]>();
  private readonly animations = new WeakMap<WireW3DModel, MotionBank>();
  private readonly damageVariants = new Map<string, Promise<string[]>>();
  private source: EngineClient['activePack'];

  constructor(client: EngineClient, textures: TextureCache) {
    this.client = client;
    this.source = client.activePack;
    this.textures = textures;
  }

  async loadRubble(key: string, color: WireObject['teamColor']): Promise<InstancedW3DHandle | null> {
    const source = this.client.activePack;
    const base = damageBase(key);
    if (!base) return null;
    let names = source?.manifest.models;
    if (!names) {
      let pending = this.damageVariants.get(base);
      if (!pending) {
        pending = this.client.fetchModelList(base).catch(() => []);
        this.damageVariants.set(base, pending);
      }
      names = await pending;
    }
    if (source !== this.client.activePack) return null;
    const rubble = damageModel(key, 'R', names);
    return rubble ? this.instantiate(rubble, color) : null;
  }

  async loadModelData(name: string): Promise<WireW3DModel | null> {
    // A previously exported pack and a newer bridge can have the same mesh
    // names but different material splits. Invalidate both together.
    if (this.source !== this.client.activePack) {
      this.dispose();
      this.source = this.client.activePack;
    }
    const key = name.trim().toLowerCase();
    if (!key) return null;
    const existing = this.rawCache.get(key);
    if (existing) return existing;
    const data = this.client.fetchModel(name);
    this.rawCache.set(key, data);
    return data;
  }

  async instantiate(
    name: string,
    teamColor: [number, number, number, number],
    castShadows = true,
  ): Promise<InstancedW3DHandle | null> {
    const data = await this.loadModelData(name);
    if (!data || data.meshes.length === 0) return null;
    return this.buildHandleFromWire(data, teamColor, castShadows);
  }

  buildHandleFromWire(
    data: WireW3DModel,
    teamColor: [number, number, number, number],
    castShadows = true,
  ): InstancedW3DHandle {
    const root = new THREE.Group();
    root.name = `w3d:${data.name}`;
    let disposed = false;

    const pivotByName = new Map<string, THREE.Object3D>();
    const pivotNodes: THREE.Object3D[] = [];
    const bones: THREE.Bone[] = [];
    const meshesByName = new Map<string, THREE.Mesh[]>();
    const skeletons: THREE.Skeleton[] = [];
    const uvAnimations: AnimatedUvEntry[] = [];
    const materials: THREE.MeshStandardMaterial[] = [];

    let turretPivot: THREE.Object3D | null = null;
    let turretPitchPivot: THREE.Object3D | null = null;
    let altTurretPivot: THREE.Object3D | null = null;
    let radarPivot: THREE.Object3D | null = null;
    const rotorPivots: THREE.Object3D[] = [];

    if (data.hierarchy && data.hierarchy.pivots.length > 0) {
      for (const p of data.hierarchy.pivots) {
        const node = new THREE.Bone();
        node.name = p.name;
        const localMat = new THREE.Matrix4().fromArray(p.localMatrix);
        localMat.decompose(node.position, node.quaternion, node.scale);
        pivotNodes.push(node);
        bones.push(node);
        pivotByName.set(p.name.toLowerCase(), node);

        const lower = p.name.toLowerCase();
        if (!turretPivot && (lower === 'turret' || lower.startsWith('turret01') || lower.endsWith('.turret'))) {
          turretPivot = node;
        } else if (!turretPitchPivot && (lower.includes('turretpitch') || lower.includes('barrel'))) {
          turretPitchPivot = node;
        } else if (!altTurretPivot && lower.includes('altturret')) {
          altTurretPivot = node;
        }
        if (!radarPivot && lower.includes('radar')) {
          radarPivot = node;
        }
        if (/^(?:rotor|mainrotor|tailrotor|propeller|prop\d)/.test(lower)) {
          rotorPivots.push(node);
        }
      }
      data.hierarchy.pivots.forEach((p, i) => {
        if (p.parentIndex >= 0 && p.parentIndex < pivotNodes.length) {
          pivotNodes[p.parentIndex].add(pivotNodes[i]);
        } else {
          root.add(pivotNodes[i]);
        }
      });
    }

    // Build HLOD mesh->bone mapping.
    const meshBoneMap = new Map<string, number>();
    for (const sub of data.hlodSubObjects) {
      if (!sub.isAggregate && !sub.isEmitter && !sub.isDazzle) {
        meshBoneMap.set(sub.meshName.toLowerCase(), sub.boneIndex);
        const leaf = sub.meshName.split('.').pop()?.toLowerCase();
        if (leaf) meshBoneMap.set(leaf, sub.boneIndex);
      }
    }

    let geos = this.geometryCache.get(data);
    if (!geos) {
      geos = data.meshes.map((m) => {
        const g = new THREE.BufferGeometry();
        g.setAttribute('position', new THREE.BufferAttribute(decodeFloat32(m.positionsB64), 3));
        g.setAttribute('normal', new THREE.BufferAttribute(decodeFloat32(m.normalsB64), 3));
        g.setAttribute('uv', new THREE.BufferAttribute(decodeFloat32(m.uvsB64), 2));
        if (m.hasExplicitVertexColors) {
          g.setAttribute('color', new THREE.BufferAttribute(decodeFloat32(m.colorsB64), 4));
        }
        g.setIndex(new THREE.BufferAttribute(decodeUint32(m.indicesB64), 1));
        if (m.isSkin && m.boneIndicesB64 && bones.length > 0) {
          const joints = decodeUint16(m.boneIndicesB64);
          if (joints.length === m.vertexCount && joints.every((j) => j < bones.length)) {
            const indices = new Uint16Array(m.vertexCount * 4);
            const weights = new Float32Array(m.vertexCount * 4);
            for (let v = 0; v < joints.length; v++) {
              indices[v * 4] = joints[v];
              weights[v * 4] = 1;
            }
            g.setAttribute('skinIndex', new THREE.BufferAttribute(indices, 4));
            g.setAttribute('skinWeight', new THREE.BufferAttribute(weights, 4));
          }
        }
        g.computeBoundingSphere();
        g.computeBoundingBox();
        return g;
      });
      this.geometryCache.set(data, geos);
    }

    const teamTint = new THREE.Color(teamColor[0], teamColor[1], teamColor[2]);

    data.meshes.forEach((m, idx) => {
      const geo = geos![idx];
      const isAlpha = m.material.blendMode === 'alpha';
      const isAdditive = m.material.blendMode === 'additive';
      const transparent = isAlpha || isAdditive || m.material.opacity < 0.99;
      const gloss = THREE.MathUtils.clamp(Math.max(...m.material.specular), 0, 1);
      const mat = new THREE.MeshStandardMaterial({
        name: m.material.name || m.name,
        color: m.isHouseColorMesh
          ? teamTint.clone()
          : new THREE.Color(
              Math.max(0.15, m.material.diffuse[0]),
              Math.max(0.15, m.material.diffuse[1]),
              Math.max(0.15, m.material.diffuse[2]),
            ),
        emissive: new THREE.Color(m.material.emissive[0], m.material.emissive[1], m.material.emissive[2]),
        // Most retail diffuse textures already have highlights painted in.
        roughness: THREE.MathUtils.lerp(0.84, Math.pow(2 / (2 + Math.max(0, m.material.shininess)), 0.25), gloss),
        metalness: 0.04,
        side: m.isTwoSided || m.material.alphaTest ? THREE.DoubleSide : THREE.FrontSide,
        transparent,
        depthWrite: !transparent,
        opacity: THREE.MathUtils.clamp(m.material.opacity, 0, 1),
        alphaTest: m.material.alphaTest ? m.material.alphaRef : 0,
        vertexColors: m.hasExplicitVertexColors && !m.isHouseColorMesh,
      });

      if (isAdditive) {
        mat.blending = THREE.AdditiveBlending;
        if (mat.emissive.getHex() === 0) mat.emissive.setScalar(1);
      } else if (m.material.blendMode === 'modulate') {
        mat.blending = THREE.MultiplyBlending;
        mat.transparent = true;
        mat.depthWrite = false;
      }
      materials.push(mat);

      const rawTexName = m.material.textureName?.trim() ?? '';
      // Some retail civilian buildings report their environment reflection map (`LAKEDUSK.tga`)
      // as the primary texture; prefer the mesh/model's own diffuse `<name>.tga` instead.
      const isEnvFallback = rawTexName && /^(lakedusk|envmap|reflect)/i.test(rawTexName);
      const resolvedTexName = isEnvFallback
        ? `${m.name.trim() || data.name}.tga`
        : rawTexName;

      if (resolvedTexName) {
        // A cutout without its mask would render and shadow as a solid quad.
        if (mat.alphaTest || mat.transparent) mat.visible = false;
        const loadPromise =
          m.material.usesZhcTexture && resolvedTexName === rawTexName
            ? this.textures.loadHouseColorVariant(resolvedTexName, teamColor)
            : this.textures.load(resolvedTexName, { repeat: true, srgb: true }).then((tex) => {
                // If the mesh name (e.g. BOX70) had no matching texture, fall back to the model name.
                if (!tex && isEnvFallback && data.name && resolvedTexName.toLowerCase() !== `${data.name}.tga`.toLowerCase()) {
                  return this.textures.load(`${data.name}.tga`, { repeat: true, srgb: true });
                }
                return tex;
              });
        void loadPromise.then((tex) => {
          if (disposed || !tex) return;
          if (geo.hasAttribute('uv')) this.surfaces.apply(mat, data.name, resolvedTexName);
          mat.visible = true;
          if (m.material.uPerSec || m.material.vPerSec || m.material.uScale !== 1 || m.material.vScale !== 1) {
            const cloned = tex.clone();
            cloned.needsUpdate = true;
            cloned.repeat.set(m.material.uScale || 1, m.material.vScale || 1);
            mat.map = cloned;
            uvAnimations.push({
              texture: cloned,
              uPerSec: m.material.uPerSec,
              vPerSec: m.material.vPerSec,
            });
          } else {
            mat.map = tex;
          }
          if (isAdditive) {
            mat.emissiveMap = mat.map;
          }
          // When a real diffuse texture is loaded, avoid darkening it with diffuse multipliers.
          if (!m.isHouseColorMesh) {
            mat.color.setRGB(1, 1, 1);
          }
          mat.needsUpdate = true;
        });
      }

      // Instantiate a real `THREE.SkinnedMesh` for skeletal infantry/animated SKIN meshes.
      let mesh: THREE.Mesh;
      if (geo.hasAttribute('skinIndex')) {
        // W3D SKIN stores points in joint-local coordinates. The bone palette
        // must therefore include each joint's complete bind transform.
        if (!skeletons.length) {
          skeletons.push(new THREE.Skeleton(bones, bones.map(() => new THREE.Matrix4())));
        }
        const skinned = new THREE.SkinnedMesh(geo, mat);
        skinned.bind(skeletons[0], new THREE.Matrix4());
        skinned.frustumCulled = false;
        mesh = skinned;
      } else {
        mesh = new THREE.Mesh(geo, mat);
      }
      mesh.name = m.name;
      mesh.castShadow = castShadows && mat.depthWrite;
      mesh.receiveShadow = true;
      mesh.userData.w3dMeshName = m.name;

      // Hide transient weapon/muzzle-flash/damage FX sub-meshes by default so idle units
      // and Model Lab previews look clean; DrawModule `subObjectVisibility` can re-enable them.
      const trimmedName = m.name.trim();
      const leaf = (trimmedName.split('.').pop() ?? trimmedName).trim().toLowerCase();
      const texNameLower = (m.material.textureName ?? '').toLowerCase();
      if (
        // The worker's crate and mine props sit far outside the body in the
        // bind pose and are only meaningful with their companion clips.
        (m.isSkin && pivotByName.has('bone_box') &&
          (leaf === 'box' || leaf === 'mined_skin')) ||
        /^(turretfx|muzzlefx|barrelfx|muzzleflash|flash|flame|tracer|blast|firefx|smoke)/i.test(leaf) ||
        (isAdditive && /(mzl|muzzle|flash|flame)/i.test(texNameLower))
      ) {
        mesh.visible = false;
      }

      // SKIN vertices already follow the skeleton and must not inherit a second pivot.
      // Rigid HLOD sub-mesh vertices are already authored in bone-local coordinates, so attach
      // directly under the pivot with only `localMat` (no `invBind` cancellation).
      const boneIdx = meshBoneMap.get(m.name.toLowerCase()) ?? meshBoneMap.get(leaf);
      const localMat = new THREE.Matrix4().fromArray(m.localTransform);
      if (Math.abs(localMat.determinant()) > 1e-6) {
        mesh.applyMatrix4(localMat);
      }
      if (!m.isSkin && boneIdx !== undefined && boneIdx >= 0 && boneIdx < pivotNodes.length) {
        pivotNodes[boneIdx].add(mesh);
      } else {
        root.add(mesh);
      }
      // The bridge can split one W3D mesh into several draw calls by texture.
      // Visibility directives must address every resulting part as a unit.
      mesh.userData.defaultVisible = mesh.visible;
      mesh.userData.heldProp = m.isSkin && pivotByName.has('bone_box') && (leaf === 'box' || leaf === 'mined_skin');
      for (const key of new Set([trimmedName.toLowerCase(), leaf, `${m.containerName.toLowerCase()}.${leaf}`])) {
        const parts = meshesByName.get(key);
        if (parts) parts.push(mesh);
        else meshesByName.set(key, [mesh]);
      }
    });

    // One immutable palette per clip and geometry, shared by every actor.
    // Poses, playback time and turret transforms remain per-instance.
    const decode = (anim: WireW3DAnimation, index: number) => ({
      index, anim, mats: decodeFloat32(anim.globalMatricesB64),
    });
    let bank = this.animations.get(data);
    if (!bank) {
      bank = { clips: data.animations.map(decode), requested: new Set() };
      this.animations.set(data, bank);
    }
    const { clips: decodedAnims, requested } = bank;
    const hierarchy = data.hierarchy?.name.trim().toLowerCase();
    const resolveAnimation = (name: string) => {
      const identity = name.trim().toLowerCase();
      const dot = identity.indexOf('.');
      if (!hierarchy || (dot >= 0 && identity.slice(0, dot) !== hierarchy)) return;
      const leaf = identity.slice(dot + 1);
      const clip = decodedAnims.find(({ anim }) => {
        const n = anim.name.toLowerCase();
        return n === leaf || n === identity;
      });
      if (clip || this.client.activePack || dot < 0 || requested.has(identity)) return clip;
      requested.add(identity);
      void this.loadModelData(`${data.name}~${identity}`).then(motion => {
        const anim = motion?.animations.find(a => a.name.toLowerCase() === identity);
        if (anim && anim.pivotCount === pivotNodes.length) decodedAnims.push(decode(anim, decodedAnims.length));
      });
      return;
    };
    const applyStride = skeletons.length ? infantryPose(pivotByName) ?? undefined : undefined;
    const rest = pivotNodes.map(p => ({ pos: p.position.clone(), q: p.quaternion.clone(), scale: p.scale.clone() }));
    const restorePose = () => {
      for (let i = 0; i < pivotNodes.length; i++) {
        const p = pivotNodes[i], r = rest[i];
        p.position.copy(r.pos);
        p.quaternion.copy(r.q);
        p.scale.copy(r.scale);
      }
    };
    const tmpGlobalA = new THREE.Matrix4();
    const tmpGlobalB = new THREE.Matrix4();
    const tmpParentInv = new THREE.Matrix4();
    const tmpLocal = new THREE.Matrix4();
    const tmpPosA = new THREE.Vector3();
    const tmpPosB = new THREE.Vector3();
    const tmpQuatA = new THREE.Quaternion();
    const tmpQuatB = new THREE.Quaternion();
    const tmpScaleA = new THREE.Vector3();
    const tmpScaleB = new THREE.Vector3();
    const parentIndices = data.hierarchy?.pivots.map((p) => p.parentIndex) ?? [];

    const applyAnimation = (animIndex: number, timeSeconds: number, loop = true): void => {
      const entry = decodedAnims[animIndex];
      if (!entry || pivotNodes.length === 0) return;
      const { anim, mats } = entry;
      const sampleCount = anim.sampleFrames.length;
      if (sampleCount === 0 || anim.pivotCount !== pivotNodes.length) return;
      const fps = Math.max(1, anim.frameRate);
      const maxFrame = Math.max(1, anim.numFrames - 1);
      const curFrame = loop ? (timeSeconds * fps) % maxFrame : THREE.MathUtils.clamp(timeSeconds * fps, 0, maxFrame);
      let s0 = 0;
      while (s0 + 1 < sampleCount && anim.sampleFrames[s0 + 1] <= curFrame) {
        s0++;
      }
      const s1 = (s0 + 1) % sampleCount;
      const f0 = anim.sampleFrames[s0];
      const f1 = anim.sampleFrames[s1];
      const span = f1 > f0 ? f1 - f0 : 1;
      const t = s1 === s0 || f1 <= f0 ? 0 : Math.max(0, Math.min(1, (curFrame - f0) / span));

      const stride = anim.pivotCount * 16;
      for (let i = 0; i < pivotNodes.length; i++) {
        const offA = s0 * stride + i * 16;
        const offB = s1 * stride + i * 16;
        tmpGlobalA.fromArray(mats, offA);
        const parentIdx = parentIndices[i] ?? -1;
        if (parentIdx >= 0 && parentIdx < pivotNodes.length) {
          tmpParentInv.fromArray(mats, s0 * stride + parentIdx * 16).invert();
          tmpLocal.multiplyMatrices(tmpParentInv, tmpGlobalA);
        } else {
          tmpLocal.copy(tmpGlobalA);
        }
        tmpLocal.decompose(tmpPosA, tmpQuatA, tmpScaleA);

        if (t > 0.001) {
          tmpGlobalB.fromArray(mats, offB);
          if (parentIdx >= 0 && parentIdx < pivotNodes.length) {
            tmpParentInv.fromArray(mats, s1 * stride + parentIdx * 16).invert();
            tmpLocal.multiplyMatrices(tmpParentInv, tmpGlobalB);
          } else {
            tmpLocal.copy(tmpGlobalB);
          }
          tmpLocal.decompose(tmpPosB, tmpQuatB, tmpScaleB);
          tmpPosA.lerp(tmpPosB, t);
          tmpQuatA.slerp(tmpQuatB, t);
          tmpScaleA.lerp(tmpScaleB, t);
        }

        const node = pivotNodes[i];
        node.position.copy(tmpPosA);
        node.quaternion.copy(tmpQuatA);
        node.scale.copy(tmpScaleA);
      }
    };

    return {
      root,
      modelName: data.name,
      pivotNodes,
      pivotByName,
      turretPivot,
      turretPitchPivot,
      altTurretPivot,
      radarPivot,
      rotorPivots,
      meshesByName,
      uvAnimations,
      materials,
      isFallback: false,
      wireModel: data,
      applyStride,
      resolveAnimation,
      restorePose,
      applyAnimation,
      dispose: () => {
        disposed = true;
        for (const mat of materials) mat.dispose();
        for (const uv of uvAnimations) uv.texture.dispose();
        for (const s of skeletons) s.dispose();
      },
    };
  }

  /**
   * Build a crisp, recognizable procedural RTS silhouette when a W3D model is
   * still streaming or when running in offline demo mode.
   */
  buildFallback(obj: WireObject): InstancedW3DHandle {
    const root = new THREE.Group();
    root.name = `fallback:${obj.templateName}`;
    const material = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.73, metalness: 0.15, side: THREE.DoubleSide });
    const key = `${obj.templateName}:${obj.objectType}:${obj.selectionRadius}:${obj.teamColor.join(',')}`;
    let parts = this.fallbackCache.get(key);
    if (!parts) {
      parts = buildFallbackParts(obj);
      this.fallbackCache.set(key, parts);
    }
    let turretPivot: THREE.Object3D | null = null;
    let radarPivot: THREE.Object3D | null = null;
    const rotorPivots: THREE.Object3D[] = [];
    for (const part of parts) {
      const mesh = new THREE.Mesh(part.geometry, material);
      mesh.name = part.name;
      mesh.position.copy(part.position);
      mesh.castShadow = obj.shadowsEnabled;
      mesh.receiveShadow = true;
      root.add(mesh);
      if (part.name === 'turret') turretPivot = mesh;
      if (part.name === 'radar') radarPivot = mesh;
      if (part.name === 'rotor') rotorPivots.push(mesh);
    }

    return {
      root,
      modelName: obj.templateName,
      pivotNodes: [],
      pivotByName: new Map(),
      turretPivot,
      turretPitchPivot: null,
      altTurretPivot: null,
      radarPivot,
      rotorPivots,
      meshesByName: new Map(),
      uvAnimations: [],
      materials: [material],
      isFallback: true,
      wireModel: null,
      applyAnimation: () => {},
      dispose: () => material.dispose(),
    };
  }

  dispose(): void {
    this.surfaces.dispose();
    for (const geos of this.geometryCache.values()) {
      for (const g of geos) g.dispose();
    }
    this.geometryCache.clear();
    for (const parts of this.fallbackCache.values()) {
      for (const part of parts) part.geometry.dispose();
    }
    this.fallbackCache.clear();
    this.rawCache.clear();
    this.damageVariants.clear();
  }
}
