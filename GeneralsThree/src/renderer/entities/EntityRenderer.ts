import { WeaponPose } from './WeaponPose.ts';
import { StructureBreakup } from './StructureBreakup.ts';
import { poseRemains } from './Remains.ts';
// Entity reconciler managing multi-draw-module W3D models (or procedural
// fallback silhouettes), live model-key swaps (construction/damage states),
// smooth pose interpolation, skeletal/turret/radar/rotor/UV animation,
// stealth/construction opacity, topple lean, selection rings, and hover highlights.

import * as THREE from 'three';
import type { W3DModelCache, InstancedW3DHandle } from '../../assets/W3DModelCache.ts';
import type { Collapse, DestructionHistory } from '../vfx/DestructionHistory.ts';
import type { FrameInterpolator } from '../../protocol/EngineClient.ts';
import type { WireDrawModel, WireObject } from '../../protocol/types.ts';

interface EntityEntry {
  id: number;
  container: THREE.Group;
  modelGroup: THREE.Group;
  handle: InstancedW3DHandle;
  extraHandles: Map<string, InstancedW3DHandle>;
  extraRequests: Set<string>;
  ring: THREE.Mesh;
  requestedModel: string;
  upgradeAttempted: boolean;
  fracture?: StructureBreakup;
}

export class EntityRenderer {
  readonly group = new THREE.Group();
  private readonly weapons = new WeaponPose();
  private readonly entries = new Map<number, EntityEntry>();
  private readonly ringGeo = new THREE.RingGeometry(0.94, 1.0, 80);
  private readonly originalMaterials = new WeakMap<THREE.MeshStandardMaterial, {
    opacity: number; transparent: boolean; depthWrite: boolean; emissive: THREE.Color; color: THREE.Color; alphaTest: number;
  }>();
  private readonly visibility = new WeakMap<InstancedW3DHandle, string>();
  private readonly playback = new WeakMap<InstancedW3DHandle, { name: string; start: number }>();
  private readonly groundNormal = new THREE.Vector3();
  private readonly up = new THREE.Vector3(0, 1, 0);
  private readonly selectedRingMat = new THREE.MeshBasicMaterial({
    color: 0x47fdb4,
    transparent: true,
    opacity: 0.92,
    side: THREE.DoubleSide,
    depthWrite: false,
  });
  private readonly hoverRingMat = new THREE.MeshBasicMaterial({
    color: 0xe6bf70,
    transparent: true,
    opacity: 0.7,
    side: THREE.DoubleSide,
    depthWrite: false,
  });
  private hoveredId: number | null = null;
  useRealW3DModels = true;
  isNight = false;

  constructor(private readonly modelCache: W3DModelCache) {
    this.group.name = 'entities-root';
    this.ringGeo.rotateX(-Math.PI / 2);
  }

  setHoveredId(id: number | null): void {
    this.hoveredId = id;
  }

  get entityCount(): number {
    return this.entries.size;
  }

  visiblePosition(id: number): THREE.Vector3 | undefined {
    const container = this.entries.get(id)?.container;
    return container?.visible ? container.position : undefined;
  }

  private animateHandle(
    handle: InstancedW3DHandle,
    obj: WireObject,
    pose: { turretAngleDeg: number; turretPitchDeg: number },
    timeSeconds: number,
    dt: number,
    draw: WireDrawModel | undefined,
    damage?: DestructionHistory,
    fall?: Collapse,
  ): void {
    if (handle.isFallback) return;
    const animName = draw?.animationName;
    const clip = animName && handle.resolveAnimation?.(animName);
    const clock = fall ? fall.frame / 30 : timeSeconds;
    if (draw && clip && animName) {
      const { index, anim } = clip;
      const duration = (anim.numFrames - 1) / Math.max(1, anim.frameRate);
      const mode = draw.animationMode.toLowerCase();
      const name = mode + ':' + animName;
      let playback = this.playback.get(handle);
      if (!playback || playback.name !== name || clock < playback.start) {
        playback = { name, start: clock };
        this.playback.set(handle, playback);
      }
      const elapsed = clock - playback.start;
      if (mode === 'manual') {
        const progress = obj.underConstruction
          ? (obj.constructionPercent > 1 ? obj.constructionPercent / 100 : obj.constructionPercent)
          : Number(obj.productionDoorPhase === 1 || obj.productionDoorPhase === 2);
        handle.applyAnimation(index, duration * progress, false);
      } else if (mode === 'once' || mode === 'oncebackwards') {
        handle.applyAnimation(index, mode === 'once' ? elapsed : duration - elapsed, false);
      } else if (mode === 'looppingpong') {
        handle.applyAnimation(index, duration ? duration - Math.abs(duration - elapsed % (2 * duration)) : 0, false);
      } else if (mode === 'loopbackwards') {
        handle.applyAnimation(index, duration ? duration - elapsed % duration : 0, false);
      } else handle.applyAnimation(index, elapsed);
    } else {
      if (this.playback.delete(handle) || draw?.weapons || draw?.turrets) handle.restorePose?.();
      handle.applyStride?.(!fall && obj.moving ? Math.sin(clock * 11 + obj.id * .75) : 0);
    }

    if (handle.radarPivot && obj.radarActive) {
      handle.radarPivot.rotation.y = timeSeconds * 1.1;
    }
    for (const rotor of handle.rotorPivots) {
      rotor.rotation.y = clock * 18;
    }
    for (const uv of handle.uvAnimations) {
      uv.texture.offset.x += uv.uPerSec * dt;
      uv.texture.offset.y += uv.vPerSec * dt;
    }

    const overrides = draw?.subObjectVisibility ?? [];
    const sig = `${this.isNight}:${!!clip}:${!!draw?.weapons}:${obj.isFiringWeapon}:${overrides.map(v => v.name + Number(v.hidden)).join(',')}`;
    if (sig !== this.visibility.get(handle)) {
      this.visibility.set(handle, sig);
      for (const [name, parts] of handle.meshesByName) {
        if (name.includes('.')) continue;
        for (const part of parts) {
          if (part.userData.heldProp) part.visible = !!clip;
          else if (name.startsWith('headlight')) part.visible = this.isNight;
          else if (/^(muzzlefx|muzzleflash|barrelfx)/.test(name)) part.visible = !draw?.weapons && !fall && obj.isFiringWeapon;
          else part.visible = part.userData.defaultVisible;
        }
      }
      for (const override of overrides) {
        const parts = handle.meshesByName.get(override.name.trim().toLowerCase());
        if (parts) for (const part of parts) part.visible = !override.hidden;
      }
    }
    this.weapons.apply(handle, obj, draw, pose, damage?.actors, !!fall);
  }

  private applyHandleOpacity(handle: InstancedW3DHandle, obj: WireObject, isGhost: boolean, opacity: number, soot: number): void {
    const factor = isGhost ? opacity * 0.55 : opacity;
    for (const mat of handle.materials) {
      let base = this.originalMaterials.get(mat);
      if (!base) {
        base = {
          opacity: mat.opacity, transparent: mat.transparent, depthWrite: mat.depthWrite,
          emissive: mat.emissive.clone(), color: mat.color.clone(), alphaTest: mat.alphaTest,
        };
        this.originalMaterials.set(mat, base);
      }
      const transparent = base.transparent || factor < 1;
      if (transparent !== mat.transparent) {
        mat.transparent = transparent;
        mat.needsUpdate = true;
      }
      mat.depthWrite = base.depthWrite && !transparent;
      mat.opacity = base.opacity * factor;
      mat.alphaTest = base.alphaTest * factor;
      mat.color.copy(base.color).multiplyScalar(1 - soot * 0.85);
      mat.emissive.copy(base.emissive).multiplyScalar(1 - soot);
      if (obj.selectionFlashRemaining > 0 && obj.selectionFlashColor) {
        const k = Math.min(1, obj.selectionFlashRemaining / 12) * 0.55;
        mat.emissive.setRGB(
          obj.selectionFlashColor[0] * k,
          obj.selectionFlashColor[1] * k,
          obj.selectionFlashColor[2] * k,
        );
      } else {
        mat.emissive.r += obj.statusTint[0];
        mat.emissive.g += obj.statusTint[1];
        mat.emissive.b += obj.statusTint[2];
      }
    }
  }

  reconcile(
    objects: WireObject[],
    interpolator: FrameInterpolator,
    alpha: number,
    timeSeconds: number,
    dt: number,
    sampleHeight: (x: number, z: number) => number,
    isLiveBridge: boolean,
    fowEnabled: boolean,
    collapses?: ReadonlyMap<number, Collapse>,
    damage?: DestructionHistory,
  ): void {
    const alive = new Set<number>();

    if (collapses?.size) {
      objects = objects.filter(o => !collapses.has(o.id));
      for (const fall of collapses.values()) if (fall.actor && !(fall.rubbleReady && fall.age >= 2.2)) objects.push(fall.actor);
    }
    for (const obj of objects) {
      const fall = collapses?.get(obj.id);
      if (obj.destroyed && !fall) continue;
      // Skip logical bridge span placeholders — bridges are rendered by RoadAndBridgeRenderer.
      if (!obj.modelKey && obj.templateName.toLowerCase().includes('bridge')) continue;
      alive.add(obj.id);

      // Avoid queuing every neutral village, supply box and enemy mesh ahead
      // of the player's base while the first frame streams over HTTP.
      const visible = !!fall || !fowEnabled || obj.fowAlpha > 0.04 || obj.isExplored > 0.5;
      let entry = this.entries.get(obj.id);
      if (!visible) {
        if (entry) entry.container.visible = false;
        continue;
      }
      const primaryKey = obj.drawModels[0]?.modelKey || obj.modelKey || obj.templateName;

      if (!entry) {
        const container = new THREE.Group();
        container.name = `entity:${obj.id}:${obj.templateName}`;
        const modelGroup = new THREE.Group();
        container.add(modelGroup);

        const handle = this.modelCache.buildFallback(obj);
        modelGroup.add(handle.root);

        const ring = new THREE.Mesh(this.ringGeo, this.selectedRingMat);
        ring.visible = false;
        ring.position.y = 0.7;
        ring.renderOrder = 2;
        container.add(ring);

        this.group.add(container);
        entry = {
          id: obj.id,
          container,
          modelGroup,
          handle,
          extraHandles: new Map(),
          extraRequests: new Set(),
          ring,
          requestedModel: primaryKey,
          upgradeAttempted: false,
        };
        this.entries.set(obj.id, entry);
      }

      // Live model-key swap (e.g., power plant finishing construction or taking damage).
      if (
        this.useRealW3DModels &&
        isLiveBridge &&
        primaryKey &&
        primaryKey.toLowerCase() !== entry.requestedModel.toLowerCase()
      ) {
        entry.requestedModel = primaryKey;
        entry.upgradeAttempted = false;
      }
      entry.container.visible = true;
      if ((!isLiveBridge || !this.useRealW3DModels) && entry.upgradeAttempted) {
        entry.upgradeAttempted = false;
        if (!entry.handle.isFallback) {
          entry.modelGroup.remove(entry.handle.root);
          entry.fracture?.dispose();
          entry.fracture = undefined;
          entry.handle.dispose();
          entry.handle = this.modelCache.buildFallback(obj);
          entry.modelGroup.add(entry.handle.root);
        }
      }

      // Asynchronously upgrade procedural silhouette (or old condition state) to real retail W3D model.
      if (this.useRealW3DModels && isLiveBridge && !entry.upgradeAttempted && entry.requestedModel) {
        entry.upgradeAttempted = true;
        const targetEntry = entry;
        const targetKey = entry.requestedModel;
        void this.modelCache
          .instantiate(targetKey, obj.teamColor, obj.shadowsEnabled)
          .then((real) => {
            if (!real) return;
            if (
              this.entries.get(targetEntry.id) !== targetEntry ||
              !targetEntry.upgradeAttempted ||
              targetEntry.requestedModel.toLowerCase() !== targetKey.toLowerCase()
            ) {
              real.dispose();
              return;
            }
            targetEntry.modelGroup.remove(targetEntry.handle.root);
            targetEntry.fracture?.dispose();
            targetEntry.fracture = undefined;
            targetEntry.handle.dispose();
            targetEntry.handle = real;
            targetEntry.modelGroup.add(real.root);
          });
      }

      // Reconcile additional drawModules (rooftop radar, beacons, construction scaffolds/cranes, flags, pumps).
      if (this.useRealW3DModels && isLiveBridge && obj.drawModels.length > 1) {
        const seenKeys = new Set<string>([primaryKey.toLowerCase()]);
        const activeExtras = new Set<string>();
        for (let i = 1; i < obj.drawModels.length; i++) {
          const dm = obj.drawModels[i];
          const k = (dm.modelKey || '').trim();
          const kLower = k.toLowerCase();
          if (!k || seenKeys.has(kLower)) continue;
          seenKeys.add(kLower);
          activeExtras.add(kLower);

          if (!entry.extraRequests.has(kLower)) {
            entry.extraRequests.add(kLower);
            const targetEntry = entry;
            void this.modelCache
              .instantiate(k, obj.teamColor, obj.shadowsEnabled)
              .then((real) => {
                if (!real) return;
                if (this.entries.get(targetEntry.id) !== targetEntry ||
                    !targetEntry.extraRequests.has(kLower) || targetEntry.extraHandles.has(kLower)) {
                  real.dispose();
                  return;
                }
                targetEntry.extraHandles.set(kLower, real);
                targetEntry.modelGroup.add(real.root);
              });
          }
        }
        // Dispose extra draw modules that are no longer active (e.g., construction crane finished).
        for (const kLower of entry.extraRequests) {
          if (!activeExtras.has(kLower)) {
            entry.extraRequests.delete(kLower);
            const h = entry.extraHandles.get(kLower);
            if (!h) continue;
            entry.modelGroup.remove(h.root);
            h.dispose();
            entry.extraHandles.delete(kLower);
          }
        }
      } else if (entry.extraRequests.size > 0) {
        for (const h of entry.extraHandles.values()) {
          entry.modelGroup.remove(h.root);
          h.dispose();
        }
        entry.extraHandles.clear();
        entry.extraRequests.clear();
      }

      const pose = interpolator.sample(obj, alpha);
      // Starting bases can arrive at the map's zero plane before a terrain
      // elevation was assigned. Preserve authored negative offsets and wrecks.
      let y = pose.y;
      if (y === 0 && obj.isStructure && obj.ownerPlayerId !== null && !obj.floatEnabled) {
        y = Math.max(0, sampleHeight(pose.x, pose.z));
      }
      if (obj.underConstruction && obj.maxHeightAbovePosition > 0 && obj.drawModels.length <= 1) {
        const progress = Math.max(
          0.08,
          Math.min(1, obj.constructionPercent > 1 ? obj.constructionPercent / 100 : obj.constructionPercent),
        );
        y -= (1 - progress) * obj.maxHeightAbovePosition * 0.7;
      }
      entry.container.position.set(pose.x, y, pose.z);

      // Hull orientation (Y-up heading) + topple/local lean + float sway applied to shared modelGroup.
      entry.modelGroup.rotation.set(0, pose.orientation, 0);
      if (Math.abs(obj.toppleLeanRadians) > 0.001) {
        const norm = Math.hypot(...obj.toppleDir) || 1;
        entry.modelGroup.rotateX(-obj.toppleLeanRadians * obj.toppleDir[1] / norm);
        entry.modelGroup.rotateZ(obj.toppleLeanRadians * obj.toppleDir[0] / norm);
      } else if (Math.abs(obj.localLean[0]) > 0.001 || Math.abs(obj.localLean[1]) > 0.001) {
        entry.modelGroup.rotateX(-obj.localLean[1]);
        entry.modelGroup.rotateZ(obj.localLean[0]);
      }
      if (obj.floatEnabled) {
        entry.modelGroup.rotation.y += obj.floatYaw;
        entry.modelGroup.rotation.x += obj.floatPitch;
      }

      const scale = Math.max(0.1, obj.meshScale || 1);
      entry.modelGroup.scale.setScalar(scale);
      if (fall?.isTree) {
        const [dx, dz] = fall.direction ?? [1, 0];
        const t = THREE.MathUtils.clamp(fall.age / .82, 0, 1);
        this.groundNormal.set(dz, 0, -dx).normalize();
        entry.modelGroup.rotateOnWorldAxis(this.groundNormal, Math.PI * .49 * t * t);
        entry.container.visible = t < 1;
      } else if (fall && !fall.isStructure) {
        poseRemains(entry.container, entry.modelGroup, fall, sampleHeight);
      }

      // Animate primary + extra draw-module handles.
      this.animateHandle(entry.handle, obj, pose, timeSeconds, dt, obj.drawModels[0], damage, fall);
      for (const [key, extra] of entry.extraHandles) {
        const dm = obj.drawModels.find(d => d.modelKey.trim().toLowerCase() === key);
        this.animateHandle(extra, obj, pose, timeSeconds, dt, dm, damage, fall);
      }

      if (obj.isStructure && !entry.handle.isFallback && !obj.underConstruction &&
          (fall || obj.healthFraction < .81)) {
        entry.fracture ??= new StructureBreakup(entry.handle.root);
        const tick = damage?.actors.tick ?? timeSeconds * 30;
        entry.fracture.update(obj, tick, damage?.actors.wounds.get(obj.id), fall);
      } else if (entry.fracture) {
        entry.fracture.dispose();
        entry.fracture = undefined;
      }
      if (fall?.isStructure) {
        if (!entry.fracture) {
          entry.container.position.y -= (fall.height + 4) * Math.min(1, fall.age / 1.28) ** 2;
          entry.container.visible = fall.age < 1.28;
        }
        for (const extra of entry.extraHandles.values()) extra.root.visible = fall.age < .18;
      } else for (const extra of entry.extraHandles.values()) extra.root.visible = true;

      // Opacity (stealth / FOW ghost dimming / selection flash envelope).
      const opacity = Math.max(
        0.15,
        Math.min(1, obj.presentationOpacity),
      );
      const isGhost = fowEnabled && obj.isExplored > 0.5 && obj.fowAlpha < 0.5;
      const soot = fall ? THREE.MathUtils.smoothstep(fall.age, 0, 0.69)
        : Math.max(obj.ash ?? 0, obj.isStructure ? 0.68 * (1 - obj.healthFraction) : 0);
      this.applyHandleOpacity(entry.handle, obj, isGhost, opacity, soot);
      for (const extra of entry.extraHandles.values()) {
        this.applyHandleOpacity(extra, obj, isGhost, opacity, soot);
      }

      // Selection / hover ring conforming slightly above ground.
      const isHovered = this.hoveredId === obj.id;
      if (!fall && (obj.selected || isHovered)) {
        entry.ring.visible = true;
        entry.ring.material = obj.selected ? this.selectedRingMat : this.hoverRingMat;
        const ringR = Math.max(7, obj.selectionRadius * 1.15);
        entry.ring.scale.set(ringR, 1, ringR);
        const groundY = sampleHeight(pose.x, pose.z);
        entry.ring.position.y = groundY - y + 0.85;
        this.groundNormal.set(
          sampleHeight(pose.x - ringR, pose.z) - sampleHeight(pose.x + ringR, pose.z),
          2 * ringR,
          sampleHeight(pose.x, pose.z - ringR) - sampleHeight(pose.x, pose.z + ringR),
        ).normalize();
        entry.ring.quaternion.setFromUnitVectors(this.up, this.groundNormal);
      } else {
        entry.ring.visible = false;
      }
    }

    // Remove destroyed / despawned entities.
    for (const [id, entry] of this.entries) {
      if (!alive.has(id)) {
        this.group.remove(entry.container);
        entry.fracture?.dispose();
        entry.handle.dispose();
        for (const h of entry.extraHandles.values()) h.dispose();
        entry.extraHandles.clear();
        this.entries.delete(id);
      }
    }
  }

  clear(): void {
    for (const entry of this.entries.values()) {
      this.group.remove(entry.container);
      entry.fracture?.dispose();
      entry.handle.dispose();
      for (const h of entry.extraHandles.values()) h.dispose();
      entry.extraHandles.clear();
    }
    this.entries.clear();
  }

  dispose(): void {
    this.clear();
    this.weapons.dispose();
    this.ringGeo.dispose();
    this.selectedRingMat.dispose();
    this.hoverRingMat.dispose();
  }
}
