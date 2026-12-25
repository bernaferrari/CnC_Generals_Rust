// W3D model loader & Three.js scene-graph builder with HTree pivots, HLOD
// sub-object attachments, house-color tinting, UV scrolling, and crisp
// procedural fallback silhouettes for offline/loading states.

import * as THREE from 'three';
import {
  decodeFloat32,
  decodeUint16,
  decodeUint32,
  type WireObject,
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
  meshByName: Map<string, THREE.Mesh>;
  uvAnimations: AnimatedUvEntry[];
  materials: THREE.MeshStandardMaterial[];
  isFallback: boolean;
  wireModel: WireW3DModel | null;
  applyAnimation: (animIndex: number, timeSeconds: number) => void;
  dispose: () => void;
}

export class W3DModelCache {
  private readonly client: EngineClient;
  private readonly textures: TextureCache;
  private readonly rawCache = new Map<string, WireW3DModel | null>();
  private readonly geometryCache = new Map<string, THREE.BufferGeometry[]>();

  constructor(client: EngineClient, textures: TextureCache) {
    this.client = client;
    this.textures = textures;
  }

  async loadModelData(name: string): Promise<WireW3DModel | null> {
    const key = name.trim().toLowerCase();
    if (!key) return null;
    if (this.rawCache.has(key)) return this.rawCache.get(key) ?? null;
    const data = await this.client.fetchModel(name);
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

    const pivotByName = new Map<string, THREE.Object3D>();
    const pivotNodes: THREE.Object3D[] = [];
    const bones: THREE.Bone[] = [];
    const boneInverses: THREE.Matrix4[] = [];
    const meshByName = new Map<string, THREE.Mesh>();
    const skeletons: THREE.Skeleton[] = [];
    const extraGeometries: THREE.BufferGeometry[] = [];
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
        boneInverses.push(new THREE.Matrix4().fromArray(p.bindGlobalMatrix).invert());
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
        if (lower.includes('rotor') || lower.includes('prop') || lower.includes('blade')) {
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

    const cacheKey = data.name.toLowerCase();
    let geos = this.geometryCache.get(cacheKey);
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
        g.computeBoundingSphere();
        g.computeBoundingBox();
        return g;
      });
      this.geometryCache.set(cacheKey, geos);
    }

    const teamTint = new THREE.Color(teamColor[0], teamColor[1], teamColor[2]);

    data.meshes.forEach((m, idx) => {
      const geo = geos![idx];
      const isAlpha = m.material.blendMode === 'alpha';
      const isAdditive = m.material.blendMode === 'additive';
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
        roughness: 0.72,
        metalness: 0.14,
        side: m.isTwoSided || m.material.alphaTest ? THREE.DoubleSide : THREE.FrontSide,
        transparent: isAlpha || isAdditive || m.material.opacity < 0.99,
        opacity: Math.max(0.05, Math.min(1, m.material.opacity)),
        alphaTest: m.material.alphaTest ? Math.max(0.35, m.material.alphaRef) : 0,
        vertexColors: m.hasExplicitVertexColors && !m.isHouseColorMesh,
      });

      if (isAdditive) {
        mat.blending = THREE.AdditiveBlending;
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
          if (!tex) return;
          if (m.material.uPerSec !== 0 || m.material.vPerSec !== 0) {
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
          // When a real diffuse texture is loaded, avoid darkening it with diffuse multipliers.
          if (!m.isHouseColorMesh) {
            mat.color.setRGB(1, 1, 1);
          }
          mat.needsUpdate = true;
        });
      }

      // Instantiate a real `THREE.SkinnedMesh` for skeletal infantry/animated SKIN meshes.
      let mesh: THREE.Mesh;
      if (m.isSkin && m.boneIndicesB64 && bones.length > 0) {
        const boneIdxArr = decodeUint16(m.boneIndicesB64);
        if (boneIdxArr.length === m.vertexCount) {
          const skinGeo = geo.clone();
          extraGeometries.push(skinGeo);
          const skinIndices = new Uint16Array(m.vertexCount * 4);
          const skinWeights = new Float32Array(m.vertexCount * 4);
          const maxBone = bones.length - 1;
          for (let v = 0; v < m.vertexCount; v++) {
            skinIndices[v * 4] = Math.min(maxBone, boneIdxArr[v]);
            skinWeights[v * 4] = 1.0;
          }
          skinGeo.setAttribute('skinIndex', new THREE.Uint16BufferAttribute(skinIndices, 4));
          skinGeo.setAttribute('skinWeight', new THREE.Float32BufferAttribute(skinWeights, 4));
          if (skeletons.length === 0) {
            skeletons.push(new THREE.Skeleton(bones, boneInverses));
          }
          const skinned = new THREE.SkinnedMesh(skinGeo, mat);
          skinned.bind(skeletons[0]);
          skinned.frustumCulled = false;
          mesh = skinned;
        } else {
          mesh = new THREE.Mesh(geo, mat);
        }
      } else {
        mesh = new THREE.Mesh(geo, mat);
      }
      mesh.name = m.name;
      mesh.castShadow = castShadows && !isAdditive;
      mesh.receiveShadow = true;
      mesh.userData.w3dMeshName = m.name;

      // Hide transient weapon/muzzle-flash/damage FX sub-meshes by default so idle units
      // and Model Lab previews look clean; DrawModule `subObjectVisibility` can re-enable them.
      const trimmedName = m.name.trim();
      const leaf = (trimmedName.split('.').pop() ?? trimmedName).trim().toLowerCase();
      const texNameLower = (m.material.textureName ?? '').toLowerCase();
      if (
        /^(turretfx|muzzlefx|muzzleflash|flash|flame|tracer|blast|firefx|smoke)/i.test(leaf) ||
        (isAdditive && /(mzl|muzzle|flash|flame)/i.test(texNameLower))
      ) {
        mesh.visible = false;
      }

      // Determine parent bone pivot (skip for SKIN meshes whose vertices are already object-space).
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
      meshByName.set(trimmedName.toLowerCase(), mesh);
      meshByName.set(leaf, mesh);
    });

    // Pre-decode skeletal animation keyframes for lightweight per-frame playback.
    const decodedAnims = data.animations.map((anim) => ({
      anim,
      mats: decodeFloat32(anim.globalMatricesB64),
    }));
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

    const applyAnimation = (animIndex: number, timeSeconds: number): void => {
      const entry = decodedAnims[animIndex];
      if (!entry || pivotNodes.length === 0) return;
      const { anim, mats } = entry;
      const sampleCount = anim.sampleFrames.length;
      if (sampleCount === 0 || anim.pivotCount !== pivotNodes.length) return;
      const fps = Math.max(1, anim.frameRate);
      const maxFrame = Math.max(1, anim.numFrames - 1);
      const curFrame = (timeSeconds * fps) % maxFrame;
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
      meshByName,
      uvAnimations,
      materials,
      isFallback: false,
      wireModel: data,
      applyAnimation,
      dispose: () => {
        for (const mat of materials) mat.dispose();
        for (const uv of uvAnimations) uv.texture.dispose();
        for (const s of skeletons) s.dispose();
        for (const g of extraGeometries) g.dispose();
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
    const materials: THREE.MeshStandardMaterial[] = [];
    const faction = new THREE.Color(obj.teamColor[0], obj.teamColor[1], obj.teamColor[2]);
    const armor = faction.clone().lerp(new THREE.Color(0x525e6c), 0.55);
    const dark = new THREE.Color(0x28303b);
    const accent = faction.clone().multiplyScalar(1.05);

    const makeMat = (color: THREE.Color, rough = 0.62, metal = 0.3): THREE.MeshStandardMaterial => {
      const m = new THREE.MeshStandardMaterial({ color, roughness: rough, metalness: metal });
      materials.push(m);
      return m;
    };

    let turretPivot: THREE.Object3D | null = null;
    let radarPivot: THREE.Object3D | null = null;
    const rotorPivots: THREE.Object3D[] = [];
    const lower = obj.templateName.toLowerCase();

    const r = Math.max(6, obj.selectionRadius || 12);

    if (obj.isStructure) {
      const baseW = r * 1.45;
      const baseD = r * 1.3;
      const baseH = lower.includes('commandcenter') ? 16 : lower.includes('power') ? 11 : 13;

      const pad = new THREE.Mesh(new THREE.BoxGeometry(baseW * 1.12, 2.2, baseD * 1.12), makeMat(dark, 0.85, 0.1));
      pad.position.y = 1.1;
      pad.castShadow = true;
      pad.receiveShadow = true;
      root.add(pad);

      const main = new THREE.Mesh(new THREE.BoxGeometry(baseW * 0.9, baseH, baseD * 0.86), makeMat(armor, 0.72, 0.2));
      main.position.y = 2.2 + baseH * 0.5;
      main.castShadow = true;
      main.receiveShadow = true;
      root.add(main);

      const trim = new THREE.Mesh(new THREE.BoxGeometry(baseW * 0.94, 2.2, baseD * 0.9), makeMat(accent, 0.5, 0.3));
      trim.position.y = 2.2 + baseH - 1.2;
      root.add(trim);

      if (lower.includes('commandcenter')) {
        const tower = new THREE.Mesh(new THREE.BoxGeometry(baseW * 0.35, 14, baseD * 0.32), makeMat(armor));
        tower.position.set(-baseW * 0.2, baseH + 8, -baseD * 0.18);
        tower.castShadow = true;
        root.add(tower);

        const dishGroup = new THREE.Group();
        dishGroup.position.set(-baseW * 0.2, baseH + 17, -baseD * 0.18);
        const dish = new THREE.Mesh(new THREE.CylinderGeometry(7, 1.5, 3, 12), makeMat(accent, 0.4, 0.45));
        dish.rotation.x = 0.65;
        dishGroup.add(dish);
        root.add(dishGroup);
        radarPivot = dishGroup;
      } else if (lower.includes('power')) {
        for (const sx of [-0.24, 0.24]) {
          const stack = new THREE.Mesh(new THREE.CylinderGeometry(5.5, 7, 18, 12), makeMat(new THREE.Color(0x9ea8b3), 0.7, 0.2));
          stack.position.set(baseW * sx, baseH + 6, 0);
          stack.castShadow = true;
          root.add(stack);
        }
      } else if (lower.includes('warfactory')) {
        const bay = new THREE.Mesh(new THREE.BoxGeometry(baseW * 0.52, baseH * 0.68, baseD * 0.25), makeMat(dark));
        bay.position.set(0, baseH * 0.35 + 2.2, baseD * 0.38);
        root.add(bay);
      }
    } else if (obj.objectType === 'aircraft') {
      const fuse = new THREE.Mesh(new THREE.BoxGeometry(16, 4.5, 5.5), makeMat(armor));
      fuse.position.y = 4;
      fuse.castShadow = true;
      root.add(fuse);

      const canopy = new THREE.Mesh(new THREE.BoxGeometry(5.5, 2.5, 4), makeMat(new THREE.Color(0x2d4a66), 0.2, 0.7));
      canopy.position.set(4, 6.2, 0);
      root.add(canopy);

      const tail = new THREE.Mesh(new THREE.BoxGeometry(12, 2.2, 2.2), makeMat(accent));
      tail.position.set(-11, 5.5, 0);
      root.add(tail);

      const rotorGroup = new THREE.Group();
      rotorGroup.position.set(0, 7.2, 0);
      const blade1 = new THREE.Mesh(new THREE.BoxGeometry(24, 0.4, 1.5), makeMat(dark, 0.5, 0.5));
      const blade2 = new THREE.Mesh(new THREE.BoxGeometry(1.5, 0.4, 24), makeMat(dark, 0.5, 0.5));
      rotorGroup.add(blade1, blade2);
      root.add(rotorGroup);
      rotorPivots.push(rotorGroup);
    } else if (obj.objectType === 'infantry') {
      const body = new THREE.Mesh(new THREE.CapsuleGeometry(2.1, 4.5, 4, 8), makeMat(accent, 0.8, 0.05));
      body.position.y = 4.2;
      body.castShadow = true;
      root.add(body);
    } else {
      // Armored vehicle / tank / dozer silhouette
      const isOverlord = lower.includes('overlord');
      const scale = isOverlord ? 1.45 : lower.includes('humvee') ? 0.78 : 1.0;

      const hull = new THREE.Mesh(new THREE.BoxGeometry(15 * scale, 4.2 * scale, 9.6 * scale), makeMat(armor));
      hull.position.y = 3.2 * scale;
      hull.castShadow = true;
      hull.receiveShadow = true;
      root.add(hull);

      for (const sz of [-5.0, 5.0]) {
        const tread = new THREE.Mesh(new THREE.BoxGeometry(16 * scale, 3.0 * scale, 2.4 * scale), makeMat(dark, 0.9, 0.1));
        tread.position.set(0, 1.6 * scale, sz * scale);
        tread.castShadow = true;
        root.add(tread);
      }

      const stripe = new THREE.Mesh(new THREE.BoxGeometry(10 * scale, 0.7 * scale, 9.9 * scale), makeMat(accent));
      stripe.position.set(-1 * scale, 5.3 * scale, 0);
      root.add(stripe);

      if (lower.includes('dozer')) {
        const blade = new THREE.Mesh(new THREE.BoxGeometry(1.6 * scale, 4.5 * scale, 12.5 * scale), makeMat(new THREE.Color(0xd1b15e), 0.55, 0.45));
        blade.position.set(9.5 * scale, 2.4 * scale, 0);
        blade.castShadow = true;
        root.add(blade);
      } else {
        const turretGroup = new THREE.Group();
        turretGroup.position.set(0, 5.5 * scale, 0);
        const turret = new THREE.Mesh(new THREE.BoxGeometry(7.5 * scale, 3.0 * scale, 6.2 * scale), makeMat(armor));
        turret.position.y = 1.4 * scale;
        turret.castShadow = true;
        turretGroup.add(turret);

        const barrels = isOverlord ? [-1.1, 1.1] : [0];
        for (const bz of barrels) {
          const barrel = new THREE.Mesh(new THREE.CylinderGeometry(0.45 * scale, 0.55 * scale, 10 * scale, 8), makeMat(dark, 0.35, 0.65));
          barrel.rotation.z = Math.PI / 2;
          barrel.position.set(7.5 * scale, 1.6 * scale, bz * scale);
          barrel.castShadow = true;
          turretGroup.add(barrel);
        }
        root.add(turretGroup);
        turretPivot = turretGroup;
      }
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
      meshByName: new Map(),
      uvAnimations: [],
      materials,
      isFallback: true,
      wireModel: null,
      applyAnimation: () => {},
      dispose: () => {
        for (const mat of materials) mat.dispose();
        root.traverse((node) => {
          if (node instanceof THREE.Mesh) {
            node.geometry.dispose();
          }
        });
      },
    };
  }

  dispose(): void {
    for (const geos of this.geometryCache.values()) {
      for (const g of geos) g.dispose();
    }
    this.geometryCache.clear();
    this.rawCache.clear();
  }
}
