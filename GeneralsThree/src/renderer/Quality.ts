export const profiles = [
  { name: 'low', dpr: 1, pixels: 1_440_000, gas: 150_000, scale: .36, steps: 22, mirror: 320, hz: 12, grass: 420 },
  { name: 'medium', dpr: 1.5, pixels: 2_560_000, gas: 270_000, scale: .48, steps: 30, mirror: 480, hz: 18, grass: 575 },
  { name: 'high', dpr: 2, pixels: 8_294_400, gas: 540_000, scale: .625, steps: 40, mirror: 640, hz: 24, grass: 735 },
] as const;

// Measure presentation intervals, including GPU waits. Ignore suspended tabs
// and one-off loading stalls. Recovery needs a longer run than downshifting.
export class Quality {
  private frames = 0;
  private slow = 0;
  private quick = 0;
  private stable = 0;
  private fixed = false;
  level = 2;

  constructor(mode: string | null, private readonly cores: number) {
    this.select(mode);
  }

  get mode() { return this.fixed ? this.profile.name : 'auto'; }

  select(mode: string | null) {
    this.slow = this.quick = this.frames = this.stable = 0;
    const index = profiles.findIndex(p => p.name === mode);
    this.fixed = index >= 0;
    this.level = this.fixed ? index : this.cores <= 4 ? 0 : this.cores <= 6 ? 1 : 2;
  }

  get profile() { return profiles[this.level]; }

  pixelRatio(width: number, height: number, device: number) {
    const { pixels, dpr } = this.profile;
    return Math.min(device, dpr, Math.max(0.65, Math.sqrt(pixels / (width * height))));
  }

  observe(ms: number) {
    if (this.fixed || !(ms > 0 && ms < 250)) return false;
    if (ms > 25) this.slow++;
    if (ms < 18.5) this.quick++;
    if (++this.frames < 120) return false;
    const previous = this.level;
    this.stable = this.quick >= 110 ? this.stable + 1 : 0;
    if (this.slow >= 48 && this.level > 0) this.level--;
    if (this.stable >= 4 && this.level < 2) this.level++;
    this.slow = this.quick = this.frames = 0;
    if (this.level !== previous) this.stable = 0;
    return this.level !== previous;
  }
}
