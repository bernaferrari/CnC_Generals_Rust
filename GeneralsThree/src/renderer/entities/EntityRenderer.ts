// Entity reconciler managing multi-draw-module W3D models (or procedural
// fallback silhouettes), live model-key swaps (construction/damage states),
// smooth pose interpolation, skeletal/turret/radar/rotor/UV animation,
// stealth/construction opacity, topple lean, selection rings, and hover highlights.

import * as THREE from 'three';
import type { W3DModelCache, InstancedW3DHandle } from '../../assets/W3DModelCache.ts';
import type { FrameInterpolator } from '../../protocol/EngineClient.ts';
import type { WireObject } from '../../protocol/types.ts';

interface EntityEntry {
  id: number;
  container: THREE.Group;
  modelGroup: THREE.Group;
  handle: InstancedW3DHandle;
  extraHandles: Map<string, InstancedW3DHandle>;
  extraPending: Set<string>;
  ring: THREE.Mesh;
  requestedModel: string;
  upgradeAttempted: boolean;
  isLiveBridgeModel: boolean;
  lastSubVisSig: string;
}

export class EntityRenderer {
  readonly group = new THREE.Group();
  private readonly entries = new Map<number, EntityEntry>();
  private readonly ringGeo = new THREE.RingGeometry(0.86, 1.0, 32);
  private readonly selectedRingMat = new THREE.MeshBasicMaterial({
    color: 0x38ff5a,
    transparent: true,
    opacity: 0.92,
    side: THREE.DoubleSide,
    depthWrite: false,
    depthTest: false,
  });
  private readonly hoverRingMat = new THREE.MeshBasicMaterial({
    color: 0xe6bf70,
    transparent: true,
    opacity: 0.7,
    side: THREE.DoubleSide,
    depthWrite: false,
    depthTest: false,
  });
  private hoveredId: number | null = null;
  useRealW3DModels = true;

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

  private animateHandle(
    handle: InstancedW3DHandle,
    obj: WireObject,
    pose: { turretAngleDeg: number; turretPitchDeg: number },
    timeSeconds: number,
    dt: number,
    animName: string | null | undefined,
  ): void {
    if (handle.wireModel && handle.wireModel.animations.length > 0 && animName) {
      const lower = animName.toLowerCase();
      let idx = handle.wireModel.animations.findIndex((a) => a.name.toLowerCase() === lower);
      if (idx < 0) idx = 0;
      handle.applyAnimation(idx, timeSeconds);
    }

    if (handle.turretPivot) {
      handle.turretPivot.rotation.y = THREE.MathUtils.degToRad(pose.turretAngleDeg);
    }
    if (handle.turretPitchPivot) {
      handle.turretPitchPivot.rotation.z = THREE.MathUtils.degToRad(pose.turretPitchDeg);
    }
    if (handle.radarPivot && obj.radarActive) {
      handle.radarPivot.rotation.y = timeSeconds * 1.1;
    }
    for (const rotor of handle.rotorPivots) {
      rotor.rotation.y += dt * 18.0;
    }
    for (const uv of handle.uvAnimations) {
      uv.texture.offset.x += uv.uPerSec * dt;
      uv.texture.offset.y += uv.vPerSec * dt;
    }
  }

  private applyHandleOpacity(handle: InstancedW3DHandle, obj: WireObject, isGhost: boolean, opacity: number): void {
    const flashing = obj.selectionFlashRemaining > 0;
    for (const mat of handle.materials) {
      if (opacity < 0.99 && !mat.transparent) {
        mat.transparent = true;
      }
      mat.opacity = isGhost ? opacity * 0.55 : opacity;
      if (flashing && obj.selectionFlashColor) {
        const k = Math.min(1, obj.selectionFlashRemaining / 12) * 0.55;
        mat.emissive.setRGB(
          obj.selectionFlashColor[0] * k,
          obj.selectionFlashColor[1] * k,
          obj.selectionFlashColor[2] * k,
        );
      } else if (isGhost) {
        mat.emissive.setRGB(0, 0, 0);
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
  ): void {
    const alive = new Set<number>();

    for (const obj of objects) {
      if (obj.destroyed) continue;
      // Skip logical bridge span placeholders — bridges are rendered by RoadAndBridgeRenderer.
      if (!obj.modelKey && obj.templateName.toLowerCase().includes('bridge')) continue;
      alive.add(obj.id);

      const primaryKey = obj.drawModels[0]?.modelKey || obj.modelKey || obj.templateName;

      let entry = this.entries.get(obj.id);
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
          extraPending: new Set(),
          ring,
          requestedModel: primaryKey,
          upgradeAttempted: false,
          isLiveBridgeModel: false,
          lastSubVisSig: '',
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
        entry.lastSubVisSig = '';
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
              targetEntry.requestedModel.toLowerCase() !== targetKey.toLowerCase()
            ) {
              real.dispose();
              return;
            }
            targetEntry.modelGroup.remove(targetEntry.handle.root);
            targetEntry.handle.dispose();
            targetEntry.handle = real;
            targetEntry.isLiveBridgeModel = true;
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

          if (!entry.extraHandles.has(kLower) && !entry.extraPending.has(kLower)) {
            entry.extraPending.add(kLower);
            const targetEntry = entry;
            void this.modelCache
              .instantiate(k, obj.teamColor, obj.shadowsEnabled)
              .then((real) => {
                targetEntry.extraPending.delete(kLower);
                if (!real) return;
                if (this.entries.get(targetEntry.id) !== targetEntry) {
                  real.dispose();
                  return;
                }
                targetEntry.extraHandles.set(kLower, real);
                targetEntry.modelGroup.add(real.root);
              });
          }
        }
        // Dispose extra draw modules that are no longer active (e.g., construction crane finished).
        for (const [kLower, h] of entry.extraHandles) {
          if (!activeExtras.has(kLower)) {
            entry.modelGroup.remove(h.root);
            h.dispose();
            entry.extraHandles.delete(kLower);
          }
        }
      } else if (entry.extraHandles.size > 0) {
        for (const h of entry.extraHandles.values()) {
          entry.modelGroup.remove(h.root);
          h.dispose();
        }
        entry.extraHandles.clear();
      }

      // Hide objects completely shrouded in FOW when enabled.
      const visible = !fowEnabled || obj.fowAlpha > 0.04 || obj.isExplored > 0.5;
      entry.container.visible = visible;
      if (!visible) continue;

      const pose = interpolator.sample(obj, alpha);
      let y = pose.y;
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
        entry.modelGroup.rotateOnAxis(
          new THREE.Vector3(obj.toppleDir[1], 0, -obj.toppleDir[0]).normalize(),
          obj.toppleLeanRadians,
        );
      }
      if (Math.abs(obj.localLean[0]) > 0.001 || Math.abs(obj.localLean[1]) > 0.001) {
        entry.modelGroup.rotation.x += obj.localLean[0];
        entry.modelGroup.rotation.z += obj.localLean[1];
      }
      if (obj.floatEnabled) {
        entry.modelGroup.rotation.y += obj.floatYaw;
        entry.modelGroup.rotation.x += obj.floatPitch;
      }

      const scale = Math.max(0.1, obj.meshScale || 1);
      entry.modelGroup.scale.setScalar(scale);

      // Animate primary + extra draw-module handles.
      this.animateHandle(entry.handle, obj, pose, timeSeconds, dt, obj.drawModels[0]?.animationName);
      for (const dm of obj.drawModels.slice(1)) {
        const extra = entry.extraHandles.get((dm.modelKey || '').toLowerCase());
        if (extra) {
          this.animateHandle(extra, obj, pose, timeSeconds, dt, dm.animationName);
        }
      }

      // Sub-object visibility overrides from active DrawModule condition state.
      if (obj.drawModels.length > 0 && !entry.handle.isFallback) {
        const visList = obj.drawModels[0].subObjectVisibility;
        if (visList.length > 0) {
          const sig = visList.map((v) => `${v.name}:${v.hidden ? 0 : 1}`).join(',');
          if (sig !== entry.lastSubVisSig) {
            entry.lastSubVisSig = sig;
            for (const v of visList) {
              const mesh = entry.handle.meshByName.get(v.name.trim().toLowerCase());
              if (mesh) mesh.visible = !v.hidden;
            }
          }
        }
      }

      // Opacity (stealth / FOW ghost dimming / selection flash envelope).
      const opacity = Math.max(
        0.15,
        Math.min(1, obj.presentationOpacity * (obj.effectivelyStealthed ? 0.45 : 1)),
      );
      const isGhost = fowEnabled && obj.isExplored > 0.5 && obj.fowAlpha < 0.5;
      this.applyHandleOpacity(entry.handle, obj, isGhost, opacity);
      for (const extra of entry.extraHandles.values()) {
        this.applyHandleOpacity(extra, obj, isGhost, opacity);
      }

      // Selection / hover ring conforming slightly above ground.
      const groundY = sampleHeight(pose.x, pose.z);
      const isHovered = this.hoveredId === obj.id;
      if (obj.selected || isHovered) {
        entry.ring.visible = true;
        entry.ring.material = obj.selected ? this.selectedRingMat : this.hoverRingMat;
        const ringR = Math.max(7, obj.selectionRadius * 1.15);
        entry.ring.scale.set(ringR, 1, ringR);
        entry.ring.position.y = Math.max(0.6, groundY - y + 0.8);
      } else {
        entry.ring.visible = false;
      }
    }

    // Remove destroyed / despawned entities.
    for (const [id, entry] of this.entries) {
      if (!alive.has(id)) {
        this.group.remove(entry.container);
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
      entry.handle.dispose();
      for (const h of entry.extraHandles.values()) h.dispose();
      entry.extraHandles.clear();
    }
    this.entries.clear();
  }

  dispose(): void {
    this.clear();
    this.ringGeo.dispose();
    this.selectedRingMat.dispose();
    this.hoverRingMat.dispose();
  }
}
