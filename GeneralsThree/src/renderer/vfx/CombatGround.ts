import * as THREE from 'three';
import type { WireWorld } from '../../protocol/types.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import type { CombatBlast, CombatField } from './CombatScene.ts';
import { CombatDebris, SURFACES, SPAN } from './CombatDebris.ts';
import { impactFragment, impactVertex } from './CombatGroundShader.ts';
import { NUCLEAR_SCAR_SECONDS } from './CombatHistory.ts';
import { CombatSurface } from './CombatSurface.ts';

export const FIELD_COLORS: Record<CombatField['kind'], THREE.Color> = {
  toxin: new THREE.Color(.75, 1, .18),
  anthrax: new THREE.Color(.60, 1, .22),
  gamma: new THREE.Color(.85, .35, 1),
  radiation: new THREE.Color(.42, 1, 1.05),
};

type Mark = THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial | THREE.MeshBasicMaterial>;
type Effect = CombatBlast | CombatField;
const { smoothstep, clamp } = THREE.MathUtils;

// Main/game_logic/landscape.rs distributes a damage pulse over 16-unit
// cells. The bridge has no advected ground memory. Reconstruct the footprint
// once and let both the contour shader and radiation particles use these cells.
export interface FieldGrid {
  texture: THREE.DataTexture;
  center: THREE.Vector2;
  cells: { x: number; z: number; weight: number }[];
}

function fieldGrid(f: CombatField, surface: CombatSurface): FieldGrid {
  const radius = clamp(f.radius, 4, 300);
  const extent = Math.floor(radius / SPAN);
  const side = extent * 2 + 5;
  const data = new Uint8Array(side * side);
  const center = new THREE.Vector2((Math.floor(f.position.x / SPAN) + .5) * SPAN,
    (Math.floor(f.position.z / SPAN) + .5) * SPAN);
  const cells: FieldGrid['cells'] = [];
  const minimum = f.kind !== 'radiation' && radius >= 7 ? .3 : .05;
  const level = surface.height(center.x, center.y);
  for (let j = -extent; j <= extent; ++j) {
    for (let i = -extent; i <= extent; ++i) {
      const d = Math.sqrt(i * i + j * j) * SPAN;
      if (d > radius) continue;
      const x = center.x + i * SPAN, z = center.y + j * SPAN;
      if (surface.at(x, z) === 'water') continue;
      // Terrain can shelter a point on the far side of a ridge.
      const mid = surface.height((x + center.x) / 2, (z + center.y) / 2);
      if (mid > .5 * (level + surface.height(x, z)) + 4) continue;
      const weight = Math.max(minimum, 1 - d / radius);
      data[(j + extent + 2) * side + i + extent + 2] = Math.round(255 * weight);
      cells.push({ x, z, weight });
    }
  }
  const texture = new THREE.DataTexture(data, side, side, THREE.RedFormat);
  texture.magFilter = texture.minFilter = THREE.LinearFilter;
  texture.needsUpdate = true;
  return { texture, center, cells };
}

// The WebGPU path uses the same terrain-conforming geometry, but no GLSL.
function falloff(): THREE.DataTexture {
  const size = 96;
  const data = new Uint8Array(size * size * 4).fill(255);
  for (let i = 0; i < size * size; ++i) {
    const x = (i % size + .5) * 2 / size - 1;
    const z = (Math.floor(i / size) + .5) * 2 / size - 1;
    const d = Math.hypot(x, z) + .035 * Math.cos(x * 31 - z * 43) + .05 * Math.sin(z * 26 + x * 13);
    data[i * 4 + 3] = Math.round(255 * (1 - smoothstep(d, .12, .87)));
  }
  const texture = new THREE.DataTexture(data, size, size);
  texture.magFilter = texture.minFilter = THREE.LinearFilter;
  texture.needsUpdate = true;
  return texture;
}

export class CombatGround {
  readonly group = new THREE.Group();
  private surface?: CombatSurface;
  private fow?: FowSystem;
  private debris?: CombatDebris;
  private soft?: THREE.DataTexture;
  private readonly marks = new Map<string, Mark>();
  private readonly grids = new Map<Mark, FieldGrid>();

  constructor() {
    this.group.name = 'combat-ground';
  }

  build(world: WireWorld, sampleHeight: (x: number, z: number) => number, fow: FowSystem, useStandardMaterials: boolean): void {
    this.dispose();
    this.surface = new CombatSurface(world, sampleHeight);
    this.fow = fow;
    this.debris = new CombatDebris(this.group, this.surface, fow, useStandardMaterials);
    if (useStandardMaterials) this.soft = falloff();
  }

  surfaceAt(x: number, z: number): CombatBlast['surface'] {
    return this.surface?.at(x, z) ?? 'earth';
  }

  heightAt(x: number, z: number): number {
    return this.surface?.height(x, z) ?? 0;
  }

  private createMark(effect: Effect): Mark {
    const { position: p, radius, id } = effect;
    const field = 'strength' in effect;
    const water = !field && effect.surface === 'water';
    const grid = field ? fieldGrid(effect, this.surface!) : null;
    const tint = field ? FIELD_COLORS[effect.kind] : SURFACES[effect.surface].tint;
    // The neutron front travels past the lethal radius while its pressure
    // dissipates. Reserve that area once instead of rebuilding each tick.
    const strategic = !field && effect.nuclear && !water && !this.soft;
    const extent = grid && !this.soft ? (grid.texture.image.width / 2 + .5) * SPAN : strategic ? Math.max(350, radius * 1.1) : radius * 1.1;
    const geo = water ? this.surface!.ripples(p.x, p.z, extent) : this.surface!.patch(p.x, p.z, extent);
    const common = { transparent: true, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -3, polygonOffsetUnits: -4 };
    const material = this.soft
      ? new THREE.MeshBasicMaterial({ ...common, map: this.soft,
        color: field ? (effect.kind === 'radiation' ? 0x484543 : 0x798b31) : water ? tint : 0x24180f })
      : new THREE.ShaderMaterial({
          ...common,
          premultipliedAlpha: true,
          vertexShader: impactVertex,
          fragmentShader: impactFragment,
          uniforms: {
            ...this.fow!.uniforms,
            uField: { value: field },
            uGrid: { value: grid?.texture ?? null },
            uGridCenter: { value: grid?.center ?? new THREE.Vector2() },
            uDose: { value: 0 },
            uFallout: { value: field && effect.kind === 'radiation' },
            uNuclear: { value: !field && effect.nuclear },
            uWater: { value: water },
            uOrigin: { value: new THREE.Vector2(p.x, p.z) },
            uTint: { value: tint },
            uRadius: { value: radius },
            uSeed: { value: (id % 997) * .35 },
            uStrength: { value: 0 },
            uTime: { value: 0 },
            uAge: { value: 0 },
            uFront: { value: 0 },
            uPressure: { value: 0 },
          },
        });
    const mark = new THREE.Mesh(geo, material);
    mark.name = field ? 'field-' + effect.kind : water ? 'impact-ripples' : 'impact-crater';
    // Dry scorch lies beneath water. Splashes and surface films sit above it.
    mark.renderOrder = field || water ? 2 : 0.5;
    if (grid) this.grids.set(mark, grid);
    this.group.add(mark);
    return mark;
  }

  private draw(effect: Effect, time: number): void {
    const { age, position: p, radius, id } = effect;
    if (!(age >= 0 && radius > 0 && Number.isFinite(p.x + p.z + radius))) return;
    const field = 'strength' in effect;
    const water = !field && effect.surface === 'water';
    const lifetime = field ? Infinity : water ? (effect.nuclear ? 4.8 : 2.9) : effect.nuclear ? NUCLEAR_SCAR_SECONDS : 12;
    const strength = field ? clamp(effect.strength, 0, 1)
      : 1 - smoothstep(age, .64 * lifetime, lifetime);
    if (!(strength > .002) || !this.fow!.visibleAt(p.x, p.z)) return;
    // Frame traces can reuse a source ID for distinct damage ticks or fields.
    const key = [effect.kind, id, p.x, p.z, radius, !field && effect.nuclear, field ? 'field' : effect.surface].join(':');
    let mesh = this.marks.get(key);
    if (!mesh) {
      mesh = this.createMark(effect);
      this.marks.set(key, mesh);
    }
    mesh.visible = true;
    // Undo particle_field.rs's optical saturation for the physical dose.
    const dose = field ? Math.min(4, -Math.log1p(-strength) / 1.6) : 0;
    const material = mesh.material;
    if (material instanceof THREE.ShaderMaterial) {
      const u = material.uniforms;
      u.uStrength.value = strength;
      u.uDose.value = dose;
      u.uTime.value = time;
      u.uAge.value = age;
      if (!field) {
        const phase = Math.min(1, age / (effect.nuclear ? 1.65 : effect.kind === 'atomic' ? .95 : .85));
        u.uFront.value = effect.frontRadius === undefined ? 1 - (1 - phase) ** 2 : effect.frontRadius / radius;
        u.uPressure.value = effect.frontStrength ?? (1 - smoothstep(phase, .35, 1));
      }
    } else {
      material.opacity = strength * (field ? (this.grids.get(mesh)!.cells.length ? .67 : 0) : .83);
      if (!field && !water) {
        const heat = Math.exp(-age * (effect.nuclear ? .58 : 1.43));
        material.color.setRGB(.015 + 2.4 * heat, .009 + .39 * heat, .006 + .045 * heat);
      }
    }
    if (field) this.debris!.field(effect, FIELD_COLORS[effect.kind], strength, this.grids.get(mesh)!, dose);
    else this.debris!.blast(effect);
  }

  update(blasts: readonly CombatBlast[], fields: readonly CombatField[], timeSeconds: number, wind?: THREE.Vector3): void {
    if (!this.debris) return;
    this.debris.begin(timeSeconds, wind);
    for (const mesh of this.marks.values()) mesh.visible = false;
    for (const b of blasts) this.draw(b, timeSeconds);
    for (const f of fields) this.draw(f, timeSeconds);
    this.debris.upload();
    for (const [key, mesh] of this.marks) {
      if (mesh.visible) continue;
      this.release(mesh);
      this.marks.delete(key);
    }
  }

  private release(mesh: Mark): void {
    this.grids.get(mesh)?.texture.dispose();
    this.grids.delete(mesh);
    mesh.removeFromParent();
    mesh.geometry.dispose();
    mesh.material.dispose();
  }

  dispose(): void {
    for (const mesh of this.marks.values()) this.release(mesh);
    this.marks.clear();
    this.debris?.dispose();
    this.soft?.dispose();
    this.debris = this.soft = this.surface = this.fow = undefined;
  }
}
