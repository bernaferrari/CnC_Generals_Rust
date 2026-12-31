import type { ClientCommand, WireAction, WireHud } from '../protocol/types.ts';

/** A different builder or a replacement button must never inherit an armed target. */
export function hasCommandOffer(hud: WireHud, offer: WireAction): boolean {
  return hud.actions?.some(a => a.enabled && a.sourceId === offer.sourceId && a.name === offer.name
    && a.kind === offer.kind && a.target === offer.target && a.label === offer.label) ?? false;
}

export function targetedCommand(
  offer: WireAction, location: [number, number, number], targetId?: number,
): ClientCommand | null {
  const { sourceId, name, target } = offer;
  if (!offer.enabled) return null;
  // Older bridges advertised build buttons without a ground-target action.
  if (target === 'none') {
    return offer.kind === 'build'
      ? { type: 'buildStructure', builderIds: [sourceId], templateName: offer.label, location }
      : null;
  }
  if (target !== 'ground' && targetId !== undefined) return { type: 'action', sourceId, name, targetId };
  return target === 'object' ? null : { type: 'action', sourceId, name, location };
}

export function actionLabel(label: string): string {
  return label.replace(/^(?:SupW|Lazr|AirF|Nuke|Inf|Tank|Demo|Chem|Slth)_/i, '')
    .replace(/^(?:Command_|Upgrade_|SCIENCE_|Superweapon|SpecialPower)/i, '')
    .replace(/^(America|China|GLA)(?=[A-Z])/, '')
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/_/g, ' ').trim();
}

export function commandButtons(hud: WireHud, promotions = false): WireAction[] {
  const actions = (hud.actions ?? []).filter(a => (a.kind === 'promotion') === promotions);
  // Older hosts and offline demos only have the production catalog.
  if (!promotions && !hud.actions && hud.canMakeProducerId !== null) {
    for (const c of hud.canMakeCameos) {
      if (c.buildableHidden) continue;
      actions.push({
        sourceId: hud.canMakeProducerId, name: '', label: c.templateName, kind: 'legacy',
        target: 'none', enabled: c.available, cost: c.buildCost, progress: null,
        status: c.available ? '' : c.helpStatus || 'Unavailable',
      });
    }
  }
  return actions.sort((a, b) => Number(b.kind === 'superweapon') - Number(a.kind === 'superweapon'));
}

/** Reuse buttons across ticks, including while the pointer is held down.
 * Progress and affordability can change at 30 Hz. */
export class CommandPanel {
  private readonly buttons = new Map<string, HTMLButtonElement>();
  private readonly actions = new Map<string, WireAction>();

  constructor(private row: HTMLElement, private onAction: (a: WireAction) => void) {}

  update(hud: WireHud, promotions = false): void {
    this.actions.clear();
    let i = 0;
    for (const a of commandButtons(hud, promotions)) {
      const id = a.sourceId + '/' + (a.name || a.label);
      if (this.actions.has(id)) continue;
      this.actions.set(id, a);
      let btn = this.buttons.get(id);
      if (!btn) {
        btn = document.createElement('button');
        btn.className = 'cameo-btn';
        const label = document.createElement('span');
        const status = document.createElement('span');
        status.className = 'cost';
        btn.append(label, status);
        btn.addEventListener('click', () => {
          const current = this.actions.get(id);
          if (current?.enabled) this.onAction(current);
        });
        this.buttons.set(id, btn);
      }
      if (this.row.children[i] !== btn) this.row.insertBefore(btn, this.row.children[i] ?? null);
      i++;
      const name = actionLabel(a.label);
      const progress = a.progress === null ? null : Math.floor(100 * a.progress);
      const state = a.status || (a.kind === 'superweapon' ? 'Ready' : a.kind === 'upgrade' ? 'Research'
        : a.target === 'object' ? 'Pick unit' : a.target !== 'none' ? 'Target' : '');
      const hint = [state, a.cost ? '$' + a.cost : '', progress !== null && progress < 100 ? progress + '%' : '']
        .filter(Boolean).join(' · ');
      const title = [name, hint, a.kind === 'superweapon' ? 'Source #' + a.sourceId : ''].filter(Boolean).join(' · ');
      if (btn.title === title && btn.disabled === !a.enabled && btn.dataset.kind === a.kind) continue;
      btn.title = title;
      btn.disabled = !a.enabled;
      btn.dataset.kind = a.kind;
      btn.style.setProperty('--progress', (progress ?? 0) + '%');
      btn.children[0].textContent = name;
      btn.children[1].textContent = hint;
    }
    for (const [id, btn] of this.buttons) {
      if (this.actions.has(id)) continue;
      btn.remove();
      this.buttons.delete(id);
    }
  }
}
