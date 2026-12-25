// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { OfflineDemoProvider } from '../protocol/OfflineDemoProvider.ts';
import type { WireAction } from '../protocol/types.ts';
import { CommandPanel, commandButtons } from './CommandPanel.ts';

const hud = new OfflineDemoProvider().nextFrame().hud;
const silo: WireAction = {
  sourceId: 42, name: 'Command_Launch', label: 'SuperweaponNeutronMissile',
  kind: 'superweapon', target: 'ground', enabled: false,
  status: 'Charging', progress: 0.35, cost: null,
};

describe('the receiving player command panel', () => {
  it('retains focus across a recharge and sends only the current source', () => {
    const row = document.createElement('div');
    const issue = vi.fn();
    const panel = new CommandPanel(row, issue);
    panel.update({ ...hud, actions: [silo, { ...silo, sourceId: 24 }] });
    const btn = row.querySelector('button')!;
    expect(btn.textContent).toContain('35%');
    btn.click();
    expect(issue).not.toHaveBeenCalled();
    const ready = { ...silo, enabled: true, progress: 1, status: '' };
    panel.update({ ...hud, actions: [ready] });
    expect(row.children).toHaveLength(1);
    expect(row.firstElementChild).toBe(btn);
    btn.click();
    expect(issue).toHaveBeenCalledWith(ready);
    panel.update({ ...hud, actions: [] });
    btn.click();
    expect(issue).toHaveBeenCalledTimes(1);
    expect(row.children).toHaveLength(0);
  });

  it('keeps all slots, separates promotions, and never invents extra build commands', () => {
    const promotion: WireAction = { ...silo, kind: 'promotion', name: 'Science', sourceId: 0 };
    const slots = Array.from({ length: 14 }, (_, i) => ({ ...silo, sourceId: i + 1 }));
    const live = { ...hud, canMakeProducerId: 17, actions: [...slots, promotion] };
    expect(commandButtons(live)).toEqual(slots);
    expect(commandButtons(live, true)).toEqual([promotion]);
    expect(commandButtons({ ...live, actions: undefined })).toHaveLength(
      hud.canMakeCameos.filter(c => !c.buildableHidden).length);
  });
});
