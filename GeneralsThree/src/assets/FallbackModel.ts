// Procedural models used by the offline scene and during asset streaming.
// Bake all rigid details together so each moving part costs one draw call.
import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import type { WireObject } from '../protocol/types.ts';

export interface FallbackPart {
  name: 'base' | 'turret' | 'radar' | 'rotor';
  position: THREE.Vector3;
  geometry: THREE.BufferGeometry;
}

class Assembly {
  private readonly pieces: THREE.BufferGeometry[] = [];

  add(geo: THREE.BufferGeometry, color: THREE.Color, x: number, y: number, z: number): void {
    const g = geo.index ? geo.toNonIndexed() : geo;
    g.translate(x, y, z);
    g.deleteAttribute('uv');
    const count = g.getAttribute('position').count;
    const colors = new Float32Array(count * 3);
    for (let i = 0; i < count; i++) color.toArray(colors, i * 3);
    g.setAttribute('color', new THREE.BufferAttribute(colors, 3));
    this.pieces.push(g);
  }

  box(color: THREE.Color, x: number, y: number, z: number, w: number, h: number, d: number, bevel = 0): void {
    this.add(bevel ? new RoundedBoxGeometry(w, h, d, 1, bevel) : new THREE.BoxGeometry(w, h, d), color, x, y, z);
  }

  part(name: FallbackPart['name'], x = 0, y = 0, z = 0): FallbackPart {
    return { name, position: new THREE.Vector3(x, y, z), geometry: mergeGeometries(this.pieces) };
  }
}

export function buildFallbackParts(obj: WireObject): FallbackPart[] {
  const base = new Assembly();
  const parts: FallbackPart[] = [];
  const name = obj.templateName.toLowerCase();
  const faction = new THREE.Color().fromArray(obj.teamColor);
  const trim = faction.clone().lerp(new THREE.Color(0xb0c3d0), 0.09);
  const armor = new THREE.Color(0x818579).lerp(faction, 0.18);
  const roof = new THREE.Color(0xaaa79b);
  const steel = new THREE.Color(0x505861);
  const rubber = new THREE.Color(0x22282c);
  const glass = new THREE.Color(0x243e51);
  const safety = new THREE.Color(0xf8b14d);

  if (obj.isStructure) {
    const r = Math.max(6, obj.selectionRadius || 12);
    const w = r * 1.45, d = r * 1.3;
    const h = name.includes('commandcenter') ? 16 : name.includes('power') ? 11 : 13;
    base.box(steel, 0, 1, 0, w * 1.1, 2.4, d * 1.1, 0.65);
    base.box(roof, 0, h / 2 + 2, 0, w * 0.9, h, d * 0.86, 0.9);
    base.box(trim, 0, h, 0, w * 0.92, 1.7, d * 0.88);
    base.box(steel, 0, h + 2.1, 0, w * 0.94, 1.1, d * 0.90, 0.32);
    base.box(armor, 0, h + 2.6, 0, w * 0.87, 0.4, d * 0.83);
    for (const side of [-1, 1]) {
      for (const x of [-0.36, -0.26, 0.26, 0.36]) {
        base.box(glass, x * w, h * 0.65, side * d * 0.43, w * 0.075, h * 0.24, 0.6);
      }
      base.box(glass, side * w * 0.45, h * 0.63, 0, 0.5, h * 0.26, d * 0.67);
      for (const z of [-0.35, -0.15, 0.15, 0.35]) {
        base.box(steel, side * w * 0.45, h * 0.5 + 1, z * d, 1.2, h, 1.4);
      }
    }
    const bay = name.includes('warfactory') ? w * 0.44 : w * 0.29;
    base.box(rubber, 0, 2 + h * 0.34, d * 0.44, bay, h * 0.68, 1.8);
    for (let i = 0; i < 4; i++) {
      base.box(steel, 0, 2.9 + i * h * 0.16, d * 0.46, bay * 0.88, h * 0.13, 1.6);
    }
    if (name.includes('commandcenter')) {
      const x = -0.21 * w, z = -0.17 * d;
      base.box(roof, x, h + 8, z, 0.34 * w, 12, 0.34 * d, 1);
      base.box(glass, x, h + 11, z, 0.35 * w, 3.5, 0.35 * d);
      base.box(trim, x, h + 14, z, 0.37 * w, 1.4, 0.38 * d);
      base.add(new THREE.CylinderGeometry(1.1, 1.7, 6, 8), steel, x, h + 17, z);
      const radar = new Assembly();
      radar.add(new THREE.CylinderGeometry(6.8, 1.3, 2.7, 18, 1, true).rotateX(0.88), roof, 0, 0, 0);
      radar.add(new THREE.CylinderGeometry(0.32, 0.32, 6, 8).rotateX(0.88), steel, 0, 1.75, 2.05);
      radar.add(new THREE.SphereGeometry(0.83, 8, 6), safety, 0, 3.25, 3.9);
      parts.push(radar.part('radar', x, h + 21, z));
    } else if (name.includes('power')) {
      for (const x of [-0.22 * w, 0.22 * w]) {
        base.add(new THREE.CylinderGeometry(4.5, 6.3, 19, 14), roof, x, h + 11, 0);
        base.add(new THREE.CylinderGeometry(4.9, 5.1, 2.4, 14), trim, x, h + 17, 0);
        base.add(new THREE.CylinderGeometry(4, 4, 0.5, 14), rubber, x, h + 20.5, 0);
      }
    }
    if (!name.includes('power')) {
      base.box(steel, w * 0.23, h + 3.6, -d * 0.15, w * 0.24, 2.1, d * 0.36);
      for (let i = 0; i < 6; i++) {
        base.box(rubber, w * 0.23, h + 4.7, d * (-0.29 + i * 0.055), w * 0.20, 0.3, d * 0.03);
      }
    }
  } else if (obj.objectType === 'aircraft') {
    base.box(armor, 0, 4, 0, 16, 5, 6, 2.2);
    base.box(glass, 4.4, 5.6, 0, 7, 4, 5.9, 1.7);
    base.box(trim, -11, 5, 0, 12, 1.9, 2.2, 0.65);
    base.box(steel, -16, 7.3, 0, 2, 5, 0.75);
    base.box(armor, 0, 4.3, 0, 4, 1, 17);
    for (const side of [-1, 1]) {
      base.add(new THREE.CylinderGeometry(1.15, 1.15, 5, 8).rotateZ(Math.PI / 2), steel, 0, 3.3, side * 7.5);
      base.box(rubber, 0, 1.3, side * 2.1, 10, 0.6, 0.55);
    }
    base.add(new THREE.CylinderGeometry(0.65, 1, 3, 8), steel, 0, 7.5, 0);
    const rotor = new Assembly();
    rotor.box(rubber, 0, 0, 0, 31, 0.3, 1.1);
    rotor.box(rubber, 0, 0, 0, 1.1, 0.3, 31);
    parts.push(rotor.part('rotor', 0, 9, 0));
  } else if (obj.objectType === 'infantry') {
    for (const z of [-0.85, 0.85]) base.box(steel, 0, 2.4, z, 1.55, 4.8, 1.35);
    base.box(armor, 0, 6.6, 0, 2.6, 4.3, 3.7, 0.65);
    base.add(new THREE.SphereGeometry(1.42, 8, 6), trim, 0, 9.6, 0);
    base.box(rubber, 2.1, 7.2, 0.8, 5.4, 0.7, 0.65);
  } else {
    const dozer = name.includes('dozer');
    const humvee = name.includes('humvee');
    const heavy = name.includes('overlord');
    base.box(armor, 0, 3.7, 0, 16, 4.4, 10, 1.6);
    for (const side of [-1, 1]) {
      if (!humvee && !dozer) base.box(rubber, 0, 1.9, side * 5, 17, 3.7, 2.5, 1.1);
      for (const x of humvee || dozer ? [-5.1, 5.1] : [-6, -3, 0, 3, 6]) {
        const r = humvee || dozer ? 2.35 : 1.43;
        base.add(new THREE.CylinderGeometry(r, r, 2.5, 12).rotateX(Math.PI / 2), rubber, x, r, side * 5);
        base.add(new THREE.CylinderGeometry(r * 0.7, r * 0.7, 0.35, 10).rotateX(Math.PI / 2), steel, x, r, side * 6.3);
      }
      base.box(trim, 0, 4.6, side * 5, 14.6, 0.72, 2.7);
      base.box(safety, 7.7, 4.5, side * 3, 0.5, 0.88, 1.4);
    }
    if (dozer || humvee) {
      base.box(glass, -1, 7, 0, 8, 4, 8.2, 1.25);
      base.box(trim, -1, 9, 0, 8.7, 0.65, 8.5);
      base.box(steel, -1, 7, 0, 0.85, 4, 8.4);
      if (dozer) {
        base.box(safety, 10, 2.8, 0, 1.6, 5.5, 14, 0.5);
        base.box(steel, 10.8, 0.5, 0, 0.65, 1, 14);
        for (const z of [-4, 4]) base.box(safety, 7, 3.4, z, 6, 1.4, 1.3);
      }
    } else {
      const turret = new Assembly();
      turret.box(armor, 0, 1.4, 0, 8.8, 3.8, 7.9, 1.4);
      turret.add(new THREE.CylinderGeometry(1.45, 1.75, 0.7, 10), steel, -1.6, 3.6, 1.2);
      turret.box(trim, -1.8, 2.05, 0, 1.2, 2.25, 7.94);
      for (const z of heavy ? [-1.15, 1.15] : [0]) {
        turret.add(new THREE.CylinderGeometry(0.45, 0.68, 11, 8).rotateZ(-Math.PI / 2), steel, 8, 1.6, z);
        turret.box(rubber, 13.2, 1.6, z, 1.9, 1.2, 1.3, 0.25);
      }
      parts.push(turret.part('turret', 0, 5.8, 0));
    }
    const scale = heavy ? 1.45 : humvee ? 0.85 : 1;
    for (const part of parts) {
      part.geometry.scale(scale, scale, scale);
      part.position.multiplyScalar(scale);
    }
    const hull = base.part('base');
    hull.geometry.scale(scale, scale, scale);
    return [hull, ...parts];
  }
  return [base.part('base'), ...parts];
}
