import { describe, expect, it } from 'vitest';
import { Quality } from './Quality.ts';

function present(q: Quality, count: number, ms: number) {
  for (let i = 0; i < count; i++) q.observe(ms);
}

describe('adaptive renderer quality', () => {
  it('ignores suspension and short stalls, then waits longer to restore detail', () => {
    const quality = new Quality('auto', 10);
    present(quality, 120, 300);
    present(quality, 25, 32);
    present(quality, 95, 16);
    expect(quality.profile.name).toBe('high');
    present(quality, 120, 33);
    expect(quality.profile.name).toBe('medium');
    present(quality, 479, 16);
    expect(quality.profile.name).toBe('medium');
    expect(quality.observe(16)).toBe(true);
    expect(quality.profile.name).toBe('high');
  });

  it('honors a fixed quality, budgets high-DPI targets and resets automatic sampling', () => {
    const quality = new Quality('low', 8);
    expect(quality.pixelRatio(1280, 720, 2)).toBe(1);
    expect(quality.pixelRatio(3840, 2160, 1)).toBeLessThan(1);
    present(quality, 1000, 16);
    expect(quality.profile.name).toBe('low');
    quality.select('medium');
    expect(quality.pixelRatio(1280, 720, 2)).toBe(1.5);
    quality.select('auto');
    expect(quality.profile.name).toBe('high');
    expect(new Quality(null, 4).profile.name).toBe('low');
  });
});
