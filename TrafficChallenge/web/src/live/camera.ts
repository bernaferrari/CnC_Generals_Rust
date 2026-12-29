// The camera is shared in world coordinates. Each canvas has its own pixel scale.
export class Camera {
  zoom = 1
  x: number
  y: number
  constructor(
    private width: number,
    private height: number,
  ) {
    this.x = width / 2
    this.y = height / 2
  }
  setZoom(value: number) {
    this.zoom = Math.max(1, Math.min(4, value))
    this.pan(0, 0)
  }
  pan(dx: number, dy: number) {
    const clamp = (center: number, size: number) => {
      const margin = size / (2 * this.zoom)
      return Math.min(size - margin, Math.max(margin, center))
    }
    this.x = clamp(this.x - dx, this.width)
    this.y = clamp(this.y - dy, this.height)
  }
  transform(width: number, height: number) {
    const scale = Math.min(width / this.width, height / this.height) * this.zoom
    // Keep letterboxed axes centered until the map fills that dimension.
    const offset = (center: number, size: number, pixels: number) =>
      size * scale <= pixels
        ? (pixels - size * scale) / 2
        : Math.max(pixels - size * scale, Math.min(0, pixels / 2 - center * scale))
    return {
      scale,
      left: offset(this.x, this.width, width),
      top: offset(this.y, this.height, height),
    }
  }
}
