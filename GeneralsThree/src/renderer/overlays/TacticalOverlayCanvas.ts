// Crisp HiDPI 2D tactical overlay canvas synced to camera viewProjection:
// - Authentic Generals health bars + veterancy pips + construction progress
// - Drag-select green marquee (`rgba(51, 255, 51, 0.6)`, 2px)
// - RMB scroll anchor crosshair
// - Move/attack order pings + waypoint lines
// - Floating combat/cash text

import * as THREE from 'three';
import { NEUTRON_REACH } from '../../protocol/StrikeRules.ts';
import type { WireFloatingText, WireObject } from '../../protocol/types.ts';

interface OrderPing {
  position: [number, number, number];
  kind: 'move' | 'attack';
  age: number;
  maxAge: number;
}

export class TacticalOverlayCanvas {
  private readonly ctx: CanvasRenderingContext2D;
  private dragRect: { x0: number; y0: number; x1: number; y1: number } | null = null;
  private pings: OrderPing[] = [];
  private hoveredId: number | null = null;
  private target?: { at: THREE.Vector3; radius: number };
  private readonly proj = new THREE.Vector3();
  healthBarMode: 'selected' | 'damaged' | 'always' | 'hover' = 'selected';

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly visiblePosition: (id: number) => THREE.Vector3 | undefined,
  ) {
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Could not acquire 2D overlay context');
    this.ctx = ctx;
  }

  setTarget(at: THREE.Vector3 | null, template = ''): void {
    // Show the full outer wave only when we know the authoritative radius.
    this.target = at ? { at, radius: /NeutronMissile/i.test(template) ? NEUTRON_REACH : 0 } : undefined;
  }

  setDragRect(rect: { x0: number; y0: number; x1: number; y1: number } | null): void {
    this.dragRect = rect;
  }

  setHoveredId(id: number | null): void {
    this.hoveredId = id;
  }

  addOrderPing(position: [number, number, number], kind: 'move' | 'attack'): void {
    this.pings.push({ position, kind, age: 0, maxAge: 0.75 });
  }

  resize(cssW: number, cssH: number, dpr: number): void {
    this.canvas.width = Math.max(1, Math.round(cssW * dpr));
    this.canvas.height = Math.max(1, Math.round(cssH * dpr));
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  private toScreen(x: number, y: number, z: number, camera: THREE.Camera, w: number, h: number): [number, number] | null {
    this.proj.set(x, y, z).project(camera);
    if (this.proj.z < -1 || this.proj.z > 1) return null;
    return [((this.proj.x + 1) * 0.5) * w, ((1 - this.proj.y) * 0.5) * h];
  }

  render(
    dt: number,
    camera: THREE.Camera,
    objects: WireObject[],
    floatingTexts: WireFloatingText[],
    rmbAnchor: [number, number] | null,
    cssW: number,
    cssH: number,
    frameNumber: number,
  ): void {
    const ctx = this.ctx;
    ctx.clearRect(0, 0, cssW, cssH);

    if (this.target) {
      const { at, radius } = this.target;
      const center = this.toScreen(at.x, at.y, at.z, camera, cssW, cssH);
      if (center) {
        ctx.save();
        ctx.strokeStyle = '#ffcb66';
        ctx.lineWidth = 1.6;
        ctx.shadowBlur = 3;
        ctx.shadowColor = '#370b00';
        if (radius) {
          ctx.beginPath();
          for (let i = 0; i <= 96; i++) {
            const a = i * Math.PI / 48;
            const p = this.toScreen(at.x + radius * Math.cos(a), at.y,
              at.z + radius * Math.sin(a), camera, cssW, cssH);
            if (p) ctx.lineTo(...p);
          }
          ctx.fillStyle = 'rgba(255,104,38,0.09)';
          ctx.fill();
          ctx.setLineDash([7, 5]);
          ctx.lineDashOffset = -frameNumber * 0.5;
          ctx.stroke();
          ctx.setLineDash([]);
        }
        ctx.translate(...center);
        ctx.beginPath();
        ctx.arc(0, 0, 14, 0, Math.PI * 2);
        for (let i = 0; i < 4; i++) {
          ctx.moveTo(7, 0);
          ctx.lineTo(22, 0);
          ctx.rotate(Math.PI * 0.5);
        }
        ctx.stroke();
        ctx.restore();
      }
    }

    // Move order waypoint lines for selected units
    ctx.save();
    ctx.lineWidth = 1.5;
    ctx.setLineDash([5, 5]);
    for (const obj of objects) {
      const dest = obj.moveDestination ?? obj.rallyPoint;
      if (!obj.selected || !dest) continue;
      const pos = this.visiblePosition(obj.id);
      if (!pos) continue;
      const a = this.toScreen(pos.x, pos.y + 2, pos.z, camera, cssW, cssH);
      const b = this.toScreen(dest[0], dest[1] + 2, dest[2], camera, cssW, cssH);
      if (!a || !b) continue;
      ctx.strokeStyle = obj.moveDestination ? 'rgba(74, 222, 128, 0.72)' : '#ffdb85';
      ctx.beginPath();
      ctx.moveTo(a[0], a[1]);
      ctx.lineTo(b[0], b[1]);
      ctx.stroke();
      if (obj.rallyPoint && !obj.moveDestination) {
        ctx.save();
        ctx.translate(...b);
        ctx.setLineDash([]);
        ctx.beginPath();
        ctx.moveTo(0, 0);
        ctx.lineTo(0, -24);
        ctx.lineTo(14, -19);
        ctx.lineTo(0, -14);
        ctx.fillStyle = '#ffcf56';
        ctx.fill();
        ctx.stroke();
        ctx.restore();
      }
    }
    ctx.restore();

    // Order pings
    for (let i = this.pings.length - 1; i >= 0; i--) {
      const p = this.pings[i];
      p.age += dt;
      if (p.age >= p.maxAge) {
        this.pings.splice(i, 1);
        continue;
      }
      const s = this.toScreen(p.position[0], p.position[1] + 1, p.position[2], camera, cssW, cssH);
      if (!s) continue;
      const t = p.age / p.maxAge;
      const rad = 6 + t * 24;
      ctx.save();
      ctx.strokeStyle = p.kind === 'attack' ? `rgba(248, 113, 113, ${1 - t})` : `rgba(74, 222, 128, ${1 - t})`;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.ellipse(s[0], s[1], rad, rad * 0.55, 0, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
    }

    // Health bars + veterancy chevrons
    for (const obj of objects) {
      if (obj.destroyed || obj.fowAlpha <= 0.1) continue;
      const show =
        this.healthBarMode === 'always' ||
        (this.healthBarMode === 'selected' && (obj.selected || this.hoveredId === obj.id)) ||
        (this.healthBarMode === 'damaged' && (obj.healthFraction < 0.99 || obj.selected)) ||
        (this.healthBarMode === 'hover' && (this.hoveredId === obj.id || obj.selected));
      if (!show) continue;

      const pos = this.visiblePosition(obj.id);
      if (!pos) continue;
      const lift = obj.maxHeightAbovePosition || (obj.isStructure ? 32 : 16);
      const s = this.toScreen(pos.x, pos.y + lift, pos.z, camera, cssW, cssH);
      if (!s) continue;

      const barW = obj.isStructure ? 48 : 30;
      const barH = 4.5;
      const x = s[0] - barW * 0.5;
      const y = s[1] - 6;

      ctx.fillStyle = 'rgba(0, 0, 0, 0.78)';
      ctx.fillRect(x - 1, y - 1, barW + 2, barH + 2);

      const f = Math.max(0, Math.min(1, obj.healthFraction));
      ctx.fillStyle = f > 0.6 ? '#4ade80' : f > 0.3 ? '#facc15' : '#ef4444';
      ctx.fillRect(x, y, barW * f, barH);

      if (obj.underConstruction) {
        ctx.fillStyle = '#67d2ff';
        const progress = obj.constructionPercent > 1 ? obj.constructionPercent / 100 : obj.constructionPercent;
        ctx.fillRect(x, y + barH + 1, barW * THREE.MathUtils.clamp(progress, 0, 1), 2);
      }

      if (obj.veterancy !== 'rookie') {
        const pips = obj.veterancy === 'heroic' ? 3 : obj.veterancy === 'elite' ? 2 : 1;
        ctx.fillStyle = '#facc15';
        for (let i = 0; i < pips; i++) {
          ctx.fillRect(x + barW + 3 + i * 4, y + 1, 2.5, barH - 1);
        }
      }
    }

    // Floating combat / cash text
    ctx.save();
    ctx.font = 'bold 12px ui-monospace, monospace';
    ctx.textAlign = 'center';
    for (const ft of floatingTexts) {
      const age = frameNumber - ft.spawnFrame;
      const lifetime = ft.timeoutFrame > ft.spawnFrame ? ft.timeoutFrame - ft.spawnFrame : 20;
      if (age < 0 || age >= lifetime) continue;
      const s = this.toScreen(ft.position[0], ft.position[1] + 18 + age * 0.8, ft.position[2], camera, cssW, cssH);
      if (!s) continue;
      const alpha = Math.min(1, (lifetime - age) / 10);
      ctx.fillStyle = `rgba(${ft.color[0]}, ${ft.color[1]}, ${ft.color[2]}, ${alpha})`;
      ctx.fillText(ft.text, s[0], s[1]);
    }
    ctx.restore();

    // Drag selection marquee (`W3DInGameUI::drawSelectionRegion`: 2px green 0x9933FF33)
    if (this.dragRect) {
      const left = Math.min(this.dragRect.x0, this.dragRect.x1);
      const top = Math.min(this.dragRect.y0, this.dragRect.y1);
      const w = Math.abs(this.dragRect.x1 - this.dragRect.x0);
      const h = Math.abs(this.dragRect.y1 - this.dragRect.y0);
      ctx.save();
      ctx.fillStyle = 'rgba(51, 255, 51, 0.08)';
      ctx.fillRect(left, top, w, h);
      ctx.strokeStyle = 'rgba(51, 255, 51, 0.65)';
      ctx.lineWidth = 2;
      ctx.strokeRect(left, top, w, h);
      ctx.restore();
    }

    // RMB scroll anchor crosshair (`InGameUI::postDraw`)
    if (rmbAnchor) {
      const [ax, ay] = rmbAnchor;
      ctx.save();
      ctx.fillStyle = '#000';
      ctx.fillRect(ax - 7, ay - 2, 14, 4);
      ctx.fillRect(ax - 2, ay - 7, 4, 14);
      ctx.fillStyle = '#22c55e';
      ctx.fillRect(ax - 6, ay - 1, 12, 2);
      ctx.fillRect(ax - 1, ay - 6, 2, 12);
      ctx.restore();
    }
  }
}
