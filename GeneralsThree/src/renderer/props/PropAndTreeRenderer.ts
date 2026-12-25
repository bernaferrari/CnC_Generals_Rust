// GPU-instanced static map trees, shrubs, rocks, and scenery props.
// Batches hundreds of identical W3D props into one `THREE.InstancedMesh` per
// visible mesh part so Lone Eagle alpine forests render in ~10-25 draw calls.

import * as THREE from 'three';
import type { TextureCache } from '../../assets/TextureCache.ts';
import type { W3DModelCache } from '../../assets/W3DModelCache.ts';
import { projectShroud } from '../fow/ProjectedShroud.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import { VegetationWind } from '../terrain/VegetationWind.ts';
import type { CombatScene } from '../vfx/CombatScene.ts';
import { buildDemoVegetation } from './DemoVegetation.ts';
import { PropDestruction, type IndexedProp, type PropDamage } from './PropDestruction.ts';
import {
  decodeFloat32,
  decodeUint32,
  type WireFrame,
  type WireHeightmap,
  type WireW3DModel,
  type WireWorldProp,
} from '../../protocol/types.ts';

export type { PropDamage } from './PropDestruction.ts';

function isTransientFxMesh(name: string, texName: string, isAdditive: boolean): boolean {
  const leaf = (name.trim().split('.').pop() ?? name).trim().toLowerCase();
  const texLower = texName.toLowerCase();
  return (
    /^(turretfx|muzzlefx|muzzleflash|flash|flame|tracer|blast|firefx|smoke)/i.test(leaf) ||
    (isAdditive && /(mzl|muzzle|flash|flame)/i.test(texLower))
  );
}

function deterministicHash(x: number, z: number, idx: number): number {
  const s = Math.sin(x * 12.9898 + z * 78.233 + idx * 37.719) * 43758.5453;
  return s - Math.floor(s);
}

/** Prop Y combines a normalized map sample with a world-space model offset. */
export function propElevation(
  [x, y, z]: WireWorldProp['position'],
  sampleHeight: (x: number, z: number) => number,
  heightmap: Pick<WireHeightmap, 'maxHeight'>,
): number {
  const ground = sampleHeight(x, z);
  const normalized = heightmap.maxHeight > 0 ? ground / heightmap.maxHeight : 0;
  return ground + (y - normalized);
}

export class PropAndTreeRenderer {
  readonly group = new THREE.Group();
  private disposables: { dispose: () => void }[] = [];
  private buildToken = 0;
  private _propCount = 0;
  private _batchCount = 0;
  readonly wind = new VegetationWind();
  private readonly destruction = new PropDestruction();

  constructor(
    private readonly modelCache: W3DModelCache,
    private readonly textures: TextureCache,
    private readonly fow?: FowSystem,
  ) {
    this.group.name = 'props-and-trees';
  }

  get propCount(): number {
    return this._propCount;
  }

  get batchCount(): number {
    return this._batchCount;
  }

  build(
    props: WireWorldProp[] | undefined,
    isLiveAssets: boolean,
    sampleHeight?: (x: number, z: number) => number,
    heightmap?: WireHeightmap | null,
  ): void {
    this.clear();
    if (!props || props.length === 0) return;

    const token = ++this.buildToken;
    this.destruction.reset(sampleHeight);
    const grouped = new Map<string, IndexedProp[]>();
    for (const [index, p] of props.entries()) {
      const key = p.modelKey.trim();
      if (!key) continue;
      const texKey = (p.textureOverride ?? '').trim().toLowerCase();
      const groupKey = `${key.toLowerCase()}|${texKey}`;
      let list = grouped.get(groupKey);
      if (!list) {
        list = [];
        grouped.set(groupKey, list);
      }
      if (sampleHeight && heightmap) {
        const y = propElevation(p.position, sampleHeight, heightmap);
        list.push({ ...p, index, position: [p.position[0], y, p.position[2]] });
      } else {
        list.push({ ...p, index });
      }
    }

    this._propCount = props.length;

    if (!isLiveAssets) {
      this.addFallbackTrees(Array.from(grouped.values()).flat());
      return;
    }

    for (const list of grouped.values()) {
      const modelKey = list[0].modelKey;
      void this.buildModelGroup(token, modelKey, list);
    }
  }

  updateWind(frame: WireFrame, combat: CombatScene): void {
    this.wind.update(frame, combat, this.fow);
  }

  /** The complete set of currently damaged props. Omitted props are restored. */
  updateDestruction(damage: readonly PropDamage[]): void {
    this.destruction.update(damage);
  }

  private addFallbackTrees(instances: IndexedProp[]): void {
    for (const mesh of buildDemoVegetation(instances, (batch, props) => this.destruction.register(batch, props))) {
      if (this.fow) projectShroud(mesh.material, this.fow);
      this.wind.attach(mesh);
      if (mesh.customDepthMaterial) this.disposables.push(mesh.customDepthMaterial);
      this.group.add(mesh);
      this.disposables.push(mesh, mesh.geometry, mesh.material);
      this._batchCount++;
    }
  }

  private async buildModelGroup(
    token: number,
    modelKey: string,
    instances: IndexedProp[],
  ): Promise<void> {
    const data = await this.modelCache.loadModelData(modelKey);
    if (token !== this.buildToken) return;
    if (!data?.meshes.length) {
      this.addFallbackTrees(instances);
      return;
    }
    this.emitInstancedMeshes(token, data, instances);
  }

  private emitInstancedMeshes(
    token: number,
    data: WireW3DModel,
    instances: IndexedProp[],
  ): void {
    const pivots = data.hierarchy?.pivots ?? [];
    const meshBoneMap = new Map<string, number>();
    for (const sub of data.hlodSubObjects) {
      if (!sub.isAggregate && !sub.isEmitter && !sub.isDazzle) {
        meshBoneMap.set(sub.meshName.toLowerCase(), sub.boneIndex);
        const leaf = sub.meshName.split('.').pop()?.toLowerCase();
        if (leaf) meshBoneMap.set(leaf, sub.boneIndex);
      }
    }

    const dummy = new THREE.Object3D();
    const bindMat = new THREE.Matrix4();
    const localMat = new THREE.Matrix4();
    const instMat = new THREE.Matrix4();
    const tint = new THREE.Color();

    for (const m of data.meshes) {
      const isAdditive = m.material.blendMode === 'additive';
      const rawTexName = m.material.textureName?.trim() ?? '';
      if (isTransientFxMesh(m.name, rawTexName, isAdditive)) continue;
      if (m.vertexCount === 0 || m.indexCount === 0) continue;

      const geo = new THREE.BufferGeometry();
      geo.setAttribute('position', new THREE.BufferAttribute(decodeFloat32(m.positionsB64), 3));
      geo.setAttribute('normal', new THREE.BufferAttribute(decodeFloat32(m.normalsB64), 3));
      geo.setAttribute('uv', new THREE.BufferAttribute(decodeFloat32(m.uvsB64), 2));
      if (m.hasExplicitVertexColors) {
        geo.setAttribute('color', new THREE.BufferAttribute(decodeFloat32(m.colorsB64), 4));
      }
      geo.setIndex(new THREE.BufferAttribute(decodeUint32(m.indicesB64), 1));
      geo.computeBoundingSphere();
      geo.computeBoundingBox();

      const hasTree = instances.some((p) => p.isTree);
      // The original trees are overlapping cards. Gradually shade lower
      // branches under the crown, keeping the authored tint and cutout alpha.
      if (hasTree && geo.boundingBox) {
        const pos = geo.getAttribute('position');
        const low = geo.boundingBox.min.y;
        const height = Math.max(1, geo.boundingBox.max.y - low);
        const color = geo.getAttribute('color') ??
          new THREE.BufferAttribute(new Float32Array(pos.count * 3).fill(1), 3);
        for (let v = 0; v < pos.count; v++) {
          const sun = THREE.MathUtils.smoothstep(pos.getY(v), low, low + height);
          color.setXYZ(v, color.getX(v) * (0.54 + 0.6 * sun),
            color.getY(v) * (0.63 + 0.48 * sun), color.getZ(v) * (0.7 + 0.35 * sun));
        }
        geo.setAttribute('color', color);
      }
      const isAlpha = m.material.blendMode === 'alpha';
      const useAlphaTest = m.material.alphaTest || (hasTree && isAlpha);
      const mat = new THREE.MeshStandardMaterial({
        name: `inst:${m.material.name || m.name}`,
        color: new THREE.Color(
          Math.max(0.25, m.material.diffuse[0]),
          Math.max(0.25, m.material.diffuse[1]),
          Math.max(0.25, m.material.diffuse[2]),
        ),
        roughness: hasTree ? 0.88 : 0.78,
        metalness: hasTree ? 0.02 : 0.08,
        side: m.isTwoSided || useAlphaTest || hasTree ? THREE.DoubleSide : THREE.FrontSide,
        transparent: !useAlphaTest && (isAlpha || isAdditive || m.material.opacity < 0.99),
        opacity: Math.max(0.1, Math.min(1, m.material.opacity)),
        alphaTest: useAlphaTest ? Math.max(0.32, Math.min(0.45, m.material.alphaRef || 0.38)) : 0,
        vertexColors: geo.hasAttribute('color'),
      });
      if (this.fow) projectShroud(mat, this.fow);

      if (isAdditive) {
        mat.blending = THREE.AdditiveBlending;
        mat.depthWrite = false;
      }

      const texOverride = instances[0]?.textureOverride?.trim() ?? '';
      const isEnvFallback = !texOverride && rawTexName && /^(lakedusk|envmap|reflect)/i.test(rawTexName);
      const fallbackTexName = isEnvFallback ? `${m.name.trim() || data.name}.tga` : rawTexName;
      const resolvedTexName = texOverride || fallbackTexName;
      if (resolvedTexName) {
        if (useAlphaTest) mat.visible = false;
        void this.textures
          .load(resolvedTexName, { repeat: true, srgb: true })
          .then((tex) => {
            if (!tex && texOverride && fallbackTexName && fallbackTexName.toLowerCase() !== texOverride.toLowerCase()) {
              return this.textures.load(fallbackTexName, { repeat: true, srgb: true });
            }
            if (!tex && isEnvFallback && data.name && resolvedTexName.toLowerCase() !== `${data.name}.tga`.toLowerCase()) {
              return this.textures.load(`${data.name}.tga`, { repeat: true, srgb: true });
            }
            return tex;
          })
          .then((tex) => {
            if (token !== this.buildToken || !tex) return;
            mat.visible = true;
            mat.map = tex;
            if (!hasTree && geo.hasAttribute('uv')) this.modelCache.surfaces.apply(mat, data.name, resolvedTexName);
            mat.color.setRGB(1, 1, 1);
            mat.needsUpdate = true;
          });
      }

      const trimmedName = m.name.trim();
      const leaf = (trimmedName.split('.').pop() ?? trimmedName).trim().toLowerCase();
      const boneIdx = meshBoneMap.get(trimmedName.toLowerCase()) ?? meshBoneMap.get(leaf);
      localMat.fromArray(m.localTransform);
      bindMat.identity();
      if (!m.isSkin && boneIdx !== undefined && boneIdx >= 0 && boneIdx < pivots.length) {
        bindMat.fromArray(pivots[boneIdx].bindGlobalMatrix);
        if (Math.abs(localMat.determinant()) > 1e-6) {
          bindMat.multiply(localMat);
        }
      } else if (Math.abs(localMat.determinant()) > 1e-6) {
        bindMat.copy(localMat);
      }

      const instMesh = new THREE.InstancedMesh(geo, mat, instances.length);
      instMesh.name = `prop:${data.name}:${trimmedName}`;
      instMesh.castShadow = !isAdditive;
      instMesh.receiveShadow = true;

      for (let i = 0; i < instances.length; i++) {
        const p = instances[i];
        dummy.position.set(p.position[0], p.position[1], p.position[2]);
        // Slight height/scale jitter for trees avoids robotic clone rows.
        const jitter = p.isTree ? 0.90 + deterministicHash(p.position[0], p.position[2], i) * 0.22 : 1.0;
        const s = Math.max(0.05, p.scale * jitter);
        dummy.rotation.set(0, p.orientation, 0);
        dummy.scale.setScalar(s);
        dummy.updateMatrix();

        instMat.multiplyMatrices(dummy.matrix, bindMat);
        instMesh.setMatrixAt(i, instMat);

        if (p.isTree) {
          const shade = 0.88 + deterministicHash(p.position[2], p.position[0], i + 17) * 0.2;
          tint.setRGB(shade, shade * 1.02, shade * 0.96);
        } else {
          const shade = 0.93 + deterministicHash(p.position[2], p.position[0], i + 31) * 0.12;
          tint.setRGB(shade, shade, shade);
        }
        instMesh.setColorAt(i, tint);
      }

      instMesh.instanceMatrix.needsUpdate = true;
      if (instMesh.instanceColor) instMesh.instanceColor.needsUpdate = true;
      this.destruction.register(instMesh, instances);
      if (hasTree) {
        this.wind.attach(instMesh);
        if (instMesh.customDepthMaterial) this.disposables.push(instMesh.customDepthMaterial);
      }

      this.group.add(instMesh);
      this.disposables.push(instMesh, geo, mat);
      this._batchCount++;
    }
  }

  clear(): void {
    this.buildToken++;
    this.destruction.reset();
    while (this.group.children.length > 0) {
      this.group.remove(this.group.children[0]);
    }
    for (const d of this.disposables) d.dispose();
    this.disposables = [];
    this._propCount = 0;
    this._batchCount = 0;
  }

  dispose(): void {
    this.clear();
  }
}
