// RTS input handler: raycasting, single/shift/box selection, RMB order vs pan,
// middle-drag orbit, scroll zoom, and tactical hotkeys.

import * as THREE from 'three';
import type { RtsCameraController } from '../camera/RtsCameraController.ts';
import type { ClientCommand, WireObject } from '../protocol/types.ts';

export interface InputCallbacks {
  getObjects: () => WireObject[];
  getSelectedIds: () => number[];
  getLocalPlayerId: () => number;
  getBasePosition: () => [number, number, number] | null;
  pickTerrain: (ndcX: number, ndcY: number) => THREE.Vector3 | null;
  sendCommand: (cmd: ClientCommand) => void;
  onDragRectChange: (rect: { x0: number; y0: number; x1: number; y1: number } | null) => void;
  onOrderPing: (pos: [number, number, number], kind: 'move' | 'attack') => void;
  onHoverChange: (objectId: number | null) => void;
  onToggleInspector: () => void;
  onTogglePause: () => void;
  onAttackMoveArmed?: (armed: boolean) => void;
  onPlacementMove?: (pos: THREE.Vector3 | null) => void;
  onPlacementConfirm?: (pos: THREE.Vector3, object: WireObject | null) => void;
  onPlacementCancel?: () => void;
}

export class InputManager {
  private readonly dom: HTMLCanvasElement;
  private readonly camera: RtsCameraController;
  private readonly cb: InputCallbacks;

  private lmbDown = false;
  private lmbStart: [number, number] = [0, 0];
  private lmbDragging = false;
  private rmbDown = false;
  private rmbStart: [number, number] = [0, 0];
  private rmbMoved = false;
  private attackMoveArmed = false;
  private placementArmed = false;
  private lastClickTime = 0;
  private lastClickTemplate = '';

  constructor(dom: HTMLCanvasElement, camera: RtsCameraController, cb: InputCallbacks) {
    this.dom = dom;
    this.camera = camera;
    this.cb = cb;
    this.bind();
  }

  private bind(): void {
    this.dom.addEventListener('contextmenu', this.onContextMenu);
    this.dom.addEventListener('pointerdown', this.onPointerDown);
    window.addEventListener('pointermove', this.onPointerMove);
    window.addEventListener('pointerup', this.onPointerUp);
    this.dom.addEventListener('wheel', this.onWheel, { passive: false });
    window.addEventListener('keydown', this.onKeyDown);
    window.addEventListener('keyup', this.onKeyUp);
    window.addEventListener('blur', this.onBlur);
  }

  dispose(): void {
    this.dom.removeEventListener('contextmenu', this.onContextMenu);
    this.dom.removeEventListener('pointerdown', this.onPointerDown);
    window.removeEventListener('pointermove', this.onPointerMove);
    window.removeEventListener('pointerup', this.onPointerUp);
    this.dom.removeEventListener('wheel', this.onWheel);
    window.removeEventListener('keydown', this.onKeyDown);
    window.removeEventListener('keyup', this.onKeyUp);
    window.removeEventListener('blur', this.onBlur);
  }

  armAttackMove(): void {
    this.placementArmed = false;
    this.cb.onPlacementCancel?.();
    this.attackMoveArmed = true;
    this.cb.onAttackMoveArmed?.(true);
  }

  setPlacementArmed(armed: boolean): void {
    this.placementArmed = armed;
    if (armed) {
      this.attackMoveArmed = false;
      this.cb.onAttackMoveArmed?.(false);
    }
  }

  private toNdc(clientX: number, clientY: number): [number, number] {
    const r = this.dom.getBoundingClientRect();
    return [((clientX - r.left) / r.width) * 2 - 1, -((clientY - r.top) / r.height) * 2 + 1];
  }

  private toLocal(clientX: number, clientY: number): [number, number] {
    const r = this.dom.getBoundingClientRect();
    return [clientX - r.left, clientY - r.top];
  }

  private projectObjectScreen(obj: WireObject): [number, number] | null {
    const r = this.dom.getBoundingClientRect();
    const v = new THREE.Vector3(obj.position[0], obj.position[1] + (obj.isStructure ? 12 : 6), obj.position[2]);
    v.project(this.camera.camera);
    if (v.z < -1 || v.z > 1) return null;
    return [((v.x + 1) * 0.5) * r.width, ((1 - v.y) * 0.5) * r.height];
  }

  private pickObjectAtScreen(lx: number, ly: number): WireObject | null {
    let best: WireObject | null = null;
    let bestDist = Infinity;
    for (const obj of this.cb.getObjects()) {
      if (obj.destroyed || obj.fowAlpha <= 0.1) continue;
      const p = this.projectObjectScreen(obj);
      if (!p) continue;
      const hitPx = Math.max(18, Math.min(48, obj.selectionRadius * 1.15));
      const d = Math.hypot(lx - p[0], ly - p[1]);
      if (d <= hitPx && d < bestDist) {
        best = obj;
        bestDist = d;
      }
    }
    return best;
  }

  private readonly onContextMenu = (e: MouseEvent): void => {
    e.preventDefault();
  };

  private readonly onPointerDown = (e: PointerEvent): void => {
    const [lx, ly] = this.toLocal(e.clientX, e.clientY);
    if (this.camera.turntableMode) {
      if (e.button === 0 || e.button === 2) {
        this.camera.startTurntableOrbit(lx, ly);
      }
      return;
    }

    if (e.button === 0) {
      if (this.placementArmed) {
        const [nx, ny] = this.toNdc(e.clientX, e.clientY);
        const hit = this.cb.pickTerrain(nx, ny);
        if (hit) {
          this.cb.onPlacementConfirm?.(hit, this.pickObjectAtScreen(lx, ly) ?? null);
        }
        return;
      }
      if (this.attackMoveArmed) {
        const [nx, ny] = this.toNdc(e.clientX, e.clientY);
        const hit = this.cb.pickTerrain(nx, ny);
        const selected = this.cb.getSelectedIds();
        if (hit && selected.length > 0) {
          const dest: [number, number, number] = [hit.x, hit.y, hit.z];
          this.cb.sendCommand({ type: 'attackMove', ids: selected, destination: dest });
          this.cb.onOrderPing(dest, 'attack');
        }
        this.attackMoveArmed = false;
        this.cb.onAttackMoveArmed?.(false);
        return;
      }
      this.lmbDown = true;
      this.lmbStart = [lx, ly];
      this.lmbDragging = false;
    } else if (e.button === 1) {
      e.preventDefault();
      this.camera.startMidOrbit(lx, ly);
    } else if (e.button === 2) {
      this.rmbDown = true;
      this.rmbStart = [lx, ly];
      this.rmbMoved = false;
    }
  };

  private readonly onPointerMove = (e: PointerEvent): void => {
    const [lx, ly] = this.toLocal(e.clientX, e.clientY);
    if (this.camera.turntableMode) {
      this.camera.moveTurntableOrbit(lx, ly);
      return;
    }

    this.camera.moveMidOrbit(lx, ly);

    if (this.placementArmed) {
      const [nx, ny] = this.toNdc(e.clientX, e.clientY);
      const hit = this.cb.pickTerrain(nx, ny);
      this.cb.onPlacementMove?.(hit);
      return;
    }

    if (this.lmbDown) {
      const dist = Math.hypot(lx - this.lmbStart[0], ly - this.lmbStart[1]);
      if (dist > 6) {
        this.lmbDragging = true;
        this.cb.onDragRectChange({ x0: this.lmbStart[0], y0: this.lmbStart[1], x1: lx, y1: ly });
      }
    } else if (this.rmbDown) {
      const dist = Math.hypot(lx - this.rmbStart[0], ly - this.rmbStart[1]);
      if (!this.rmbMoved && dist > 6) {
        this.rmbMoved = true;
        this.camera.startRmbScroll(lx, ly);
      }
      if (this.rmbMoved) {
        this.camera.moveRmbScroll(lx, ly);
      }
    } else {
      const hover = this.pickObjectAtScreen(lx, ly);
      this.cb.onHoverChange(hover ? hover.id : null);
    }
  };

  private readonly onPointerUp = (e: PointerEvent): void => {
    const [lx, ly] = this.toLocal(e.clientX, e.clientY);
    if (this.camera.turntableMode) {
      this.camera.endTurntableOrbit();
      return;
    }

    if (e.button === 1) {
      this.camera.endMidOrbit();
      return;
    }

    if (e.button === 0 && this.lmbDown) {
      this.lmbDown = false;
      if (this.lmbDragging) {
        const minX = Math.min(this.lmbStart[0], lx);
        const maxX = Math.max(this.lmbStart[0], lx);
        const minY = Math.min(this.lmbStart[1], ly);
        const maxY = Math.max(this.lmbStart[1], ly);
        const ids: number[] = [];
        for (const obj of this.cb.getObjects()) {
          if (obj.destroyed || !obj.isUnit || obj.fowAlpha <= 0.1) continue;
          const p = this.projectObjectScreen(obj);
          if (!p) continue;
          if (p[0] >= minX && p[0] <= maxX && p[1] >= minY && p[1] <= maxY) {
            ids.push(obj.id);
          }
        }
        this.cb.sendCommand({ type: 'select', ids, additive: e.shiftKey });
        this.cb.onDragRectChange(null);
        this.lmbDragging = false;
      } else {
        const hitObj = this.pickObjectAtScreen(lx, ly);
        const now = performance.now();
        if (hitObj) {
          if (now - this.lastClickTime < 350 && hitObj.templateName === this.lastClickTemplate) {
            // Double click selects all visible units of same template.
            const ids = this.cb
              .getObjects()
              .filter((o) => !o.destroyed && o.templateName === hitObj.templateName && o.ownerPlayerId === hitObj.ownerPlayerId)
              .map((o) => o.id);
            this.cb.sendCommand({ type: 'select', ids, additive: e.shiftKey });
          } else {
            this.cb.sendCommand({ type: 'select', ids: [hitObj.id], additive: e.shiftKey });
          }
          this.lastClickTime = now;
          this.lastClickTemplate = hitObj.templateName;
        } else if (!e.shiftKey) {
          this.cb.sendCommand({ type: 'select', ids: [], additive: false });
        }
      }
      return;
    }

    if (e.button === 2 && this.rmbDown) {
      this.rmbDown = false;
      if (this.rmbMoved) {
        this.camera.endRmbScroll();
        this.rmbMoved = false;
      } else {
        // Right click order
        if (this.placementArmed) {
          this.placementArmed = false;
          this.cb.onPlacementCancel?.();
          return;
        }
        if (this.attackMoveArmed) {
          this.attackMoveArmed = false;
          this.cb.onAttackMoveArmed?.(false);
          return;
        }
        const selected = this.cb.getSelectedIds();
        if (selected.length === 0) return;
        const hitObj = this.pickObjectAtScreen(lx, ly);
        const localPlayer = this.cb.getLocalPlayerId();
        if (hitObj && hitObj.ownerPlayerId !== null && hitObj.ownerPlayerId !== localPlayer) {
          this.cb.sendCommand({ type: 'attackTarget', ids: selected, targetId: hitObj.id });
          this.cb.onOrderPing(hitObj.position, 'attack');
        } else {
          const [nx, ny] = this.toNdc(e.clientX, e.clientY);
          const hit = this.cb.pickTerrain(nx, ny);
          if (hit) {
            const dest: [number, number, number] = [hit.x, hit.y, hit.z];
            this.cb.sendCommand({ type: 'move', ids: selected, destination: dest });
            this.cb.onOrderPing(dest, 'move');
          }
        }
      }
    }
  };

  private readonly onWheel = (e: WheelEvent): void => {
    e.preventDefault();
    this.camera.zoom(e.deltaY);
  };

  private readonly onKeyDown = (e: KeyboardEvent): void => {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLSelectElement) {
      return;
    }
    this.camera.setKeyDown(e.code);
    if (e.code === 'F1') {
      e.preventDefault();
      this.cb.onToggleInspector();
    } else if (e.code === 'Space') {
      e.preventDefault();
      this.cb.onTogglePause();
    } else if (e.code === 'Home' || e.code === 'KeyH') {
      const base = this.cb.getBasePosition();
      if (base) this.camera.focusAt(base[0], base[2]);
    } else if (e.code === 'KeyX') {
      const selected = this.cb.getSelectedIds();
      if (selected.length > 0) this.cb.sendCommand({ type: 'stop', ids: selected });
    } else if (e.code === 'KeyF') {
      this.armAttackMove();
    } else if (e.code === 'Escape') {
      if (this.placementArmed) {
        this.placementArmed = false;
        this.cb.onPlacementCancel?.();
      }
      this.attackMoveArmed = false;
      this.cb.onAttackMoveArmed?.(false);
    }
  };

  private readonly onKeyUp = (e: KeyboardEvent): void => {
    this.camera.setKeyUp(e.code);
  };

  private readonly onBlur = (): void => {
    this.camera.clearKeys();
    this.lmbDown = false;
    this.rmbDown = false;
    this.camera.endRmbScroll();
    this.camera.endMidOrbit();
    this.camera.endTurntableOrbit();
    this.cb.onDragRectChange(null);
  };
}
