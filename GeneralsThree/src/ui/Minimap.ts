// Interactive tactical minimap canvas: terrain elevation bake, team blips,
// camera ground frustum quad, LMB drag-to-pan, RMB move order.

import type { RtsCameraController } from '../camera/RtsCameraController.ts';
import type { ClientCommand, WireObject } from '../protocol/types.ts';

export class Minimap {
  readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private bounds = { minX: 0, maxX: 1000, minZ: 0, maxZ: 1000 };
  private dragging = false;

  constructor(
    canvas: HTMLCanvasElement,
    private readonly camera: RtsCameraController,
    private readonly getSelectedIds: () => number[],
    private readonly sendCommand: (cmd: ClientCommand) => void,
    private readonly sampleHeight: (x: number, z: number) => number,
  ) {
    this.canvas = canvas;
    const ctx = canvas.getContext('2d');
    if (!ctx) throw new Error('Could not create minimap 2D context');
    this.ctx = ctx;

    canvas.addEventListener('contextmenu', (e) => e.preventDefault());
    canvas.addEventListener('pointerdown', (e) => {
      const [wx, wz] = this.pointerToWorld(e);
      if (e.button === 0) {
        this.dragging = true;
        this.camera.focusAt(wx, wz);
      } else if (e.button === 2) {
        const ids = this.getSelectedIds();
        if (ids.length > 0) {
          this.sendCommand({
            type: 'move',
            ids,
            destination: [wx, this.sampleHeight(wx, wz), wz],
          });
        }
      }
    });
    window.addEventListener('pointermove', (e) => {
      if (!this.dragging) return;
      const [wx, wz] = this.pointerToWorld(e);
      this.camera.focusAt(wx, wz);
    });
    window.addEventListener('pointerup', () => {
      this.dragging = false;
    });
  }

  setBounds(bounds: { minX: number; maxX: number; minZ: number; maxZ: number }): void {
    this.bounds = bounds;
  }

  private pointerToWorld(e: PointerEvent): [number, number] {
    const r = this.canvas.getBoundingClientRect();
    const u = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
    const v = Math.max(0, Math.min(1, (e.clientY - r.top) / r.height));
    return [
      this.bounds.minX + u * (this.bounds.maxX - this.bounds.minX),
      this.bounds.minZ + v * (this.bounds.maxZ - this.bounds.minZ),
    ];
  }

  private worldToPx(wx: number, wz: number): [number, number] {
    const spanX = Math.max(1, this.bounds.maxX - this.bounds.minX);
    const spanZ = Math.max(1, this.bounds.maxZ - this.bounds.minZ);
    return [
      ((wx - this.bounds.minX) / spanX) * this.canvas.width,
      ((wz - this.bounds.minZ) / spanZ) * this.canvas.height,
    ];
  }

  render(
    baseCanvas: HTMLCanvasElement | null,
    objects: WireObject[],
    fowOverlay?: {
      canvas: HTMLCanvasElement | null;
      bounds: { minX: number; minZ: number; sizeX: number; sizeZ: number } | null;
      enabled: boolean;
    },
  ): void {
    const ctx = this.ctx;
    const w = this.canvas.width;
    const h = this.canvas.height;
    ctx.clearRect(0, 0, w, h);

    if (baseCanvas) {
      ctx.drawImage(baseCanvas, 0, 0, w, h);
    } else {
      ctx.fillStyle = '#07111e';
      ctx.fillRect(0, 0, w, h);
    }

    // Optional live FOW shroud overlay aligned to world coordinates,
    // filling outer border margins outside the padded shroud grid with shroud tint.
    if (fowOverlay?.enabled && fowOverlay.canvas && fowOverlay.bounds) {
      const fb = fowOverlay.bounds;
      const [dx0, dy0] = this.worldToPx(fb.minX, fb.minZ);
      const [dx1, dy1] = this.worldToPx(fb.minX + fb.sizeX, fb.minZ + fb.sizeZ);
      ctx.save();
      ctx.fillStyle = 'rgba(8, 14, 22, 0.76)';
      ctx.beginPath();
      ctx.rect(0, 0, w, h);
      ctx.rect(dx0, dy0, dx1 - dx0, dy1 - dy0);
      ctx.fill('evenodd');
      ctx.restore();
      ctx.drawImage(fowOverlay.canvas, dx0, dy0, dx1 - dx0, dy1 - dy0);
    }

    // Unit & structure blips
    for (const obj of objects) {
      if (obj.destroyed || obj.fowAlpha <= 0.1) continue;
      const [px, py] = this.worldToPx(obj.position[0], obj.position[2]);
      const r = Math.round(obj.teamColor[0] * 255);
      const g = Math.round(obj.teamColor[1] * 255);
      const b = Math.round(obj.teamColor[2] * 255);
      ctx.fillStyle = obj.selected ? '#ffffff' : `rgb(${r},${g},${b})`;
      const s = obj.isStructure ? 5 : 3;
      ctx.fillRect(px - s * 0.5, py - s * 0.5, s, s);
    }

    // Camera frustum quad
    const corners = this.camera.getGroundFrustumCorners(this.camera.target.y);
    if (corners.length === 4) {
      ctx.save();
      ctx.strokeStyle = 'rgba(230, 191, 112, 0.9)';
      ctx.lineWidth = 1.4;
      ctx.beginPath();
      corners.forEach(([wx, wz], idx) => {
        const [px, py] = this.worldToPx(wx, wz);
        if (idx === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      });
      ctx.closePath();
      ctx.stroke();
      ctx.restore();
    }
  }
}
