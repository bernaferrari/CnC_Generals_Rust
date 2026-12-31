// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { PerspectiveCamera } from 'three';
import { RtsCameraController } from '../camera/RtsCameraController.ts';
import { OfflineDemoProvider } from '../protocol/OfflineDemoProvider.ts';
import type { WireAction } from '../protocol/types.ts';
import { CommandPanel, commandButtons, hasCommandOffer, targetedCommand } from './CommandPanel.ts';
import { Hud } from './Hud.ts';

vi.mock('./Minimap.ts', () => ({ Minimap: class { render() {} } }));

const hud = new OfflineDemoProvider().nextFrame().hud;
const silo: WireAction = {
  sourceId: 42, name: 'Command_Launch', label: 'SuperweaponNeutronMissile',
  kind: 'superweapon', target: 'ground', enabled: false,
  status: 'Charging', progress: 0.35, cost: null,
};
const build: WireAction = {
  sourceId: 13, name: 'Command_ConstructAmericaPowerPlant', label: 'AmericaPowerPlant',
  kind: 'build', target: 'ground', enabled: true, status: '', progress: null, cost: 800,
};

describe('the receiving player command panel', () => {
  it('retains the clicked builder and command through ground placement, even over an object', () => {
    const root = document.createElement('div');
    const onAction = vi.fn();
    const onStartPlacement = vi.fn();
    const sendCommand = vi.fn();
    const panel = new Hud(root, new RtsCameraController(new PerspectiveCamera()), {
      onAction, onStartPlacement, sendCommand, getSelectedIds: () => [42], sampleHeight: () => 0,
      onToggleInspector: vi.fn(), onToggleLab: vi.fn(), onArmAttackMove: vi.fn(), onResetCamera: vi.fn(),
    });
    const frame = new OfflineDemoProvider().nextFrame();
    const stats = { fps: 60, frameMs: 16, drawCalls: 0, triangles: 0, entityCount: 0, particleCount: 0 };
    frame.hud.actions = [{ ...build, sourceId: 42 }, build];
    panel.update(frame, stats, null);
    root.querySelectorAll<HTMLButtonElement>('.cameo-btn')[1].click();
    expect(onAction).toHaveBeenCalledWith(build);
    expect(onStartPlacement).not.toHaveBeenCalled();
    expect(sendCommand).not.toHaveBeenCalled();
    expect(targetedCommand(onAction.mock.calls[0][0], [40, 5, 20], 42)).toEqual({
      type: 'action', sourceId: 13, name: build.name, location: [40, 5, 20],
    });

    frame.hud.actions = undefined;
    frame.hud.canMakeCameos[0].templateName = build.label;
    panel.update(frame, stats, null);
    root.querySelector<HTMLButtonElement>('.cameo-btn')!.click();
    expect(onStartPlacement).toHaveBeenCalledWith(build.label);
    expect(onAction).toHaveBeenCalledTimes(1);
  });

  it('cancels replaced or disabled placements and preserves older bridge commands', () => {
    expect(hasCommandOffer({ ...hud, actions: [{ ...build, cost: 700 }] }, build)).toBe(true);
    for (const change of [{ enabled: false }, { sourceId: 42 }, { name: 'Other' }, { label: 'AmericaBarracks' },
      { target: 'none' as const }, { kind: 'power' as const }]) {
      expect(hasCommandOffer({ ...hud, actions: [{ ...build, ...change }] }, build)).toBe(false);
    }
    expect(hasCommandOffer(hud, build)).toBe(false);
    expect(targetedCommand({ ...build, target: 'none' }, [1, 2, 3])).toEqual({
      type: 'buildStructure', builderIds: [13], templateName: build.label, location: [1, 2, 3],
    });
    const power: WireAction = { ...silo, enabled: true, target: 'object' };
    expect(targetedCommand(power, [1, 2, 3])).toBeNull();
    expect(targetedCommand(power, [1, 2, 3], 17)).toEqual({
      type: 'action', sourceId: 42, name: silo.name, targetId: 17,
    });
  });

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
