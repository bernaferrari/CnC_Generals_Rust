// Match three_bridge/pack.rs. A structure may still show its construction
// scaffold, have a damage stage or carry a snow/night/glow suffix.
export type DamageStage = 'D' | 'E' | 'R';
const suffix = /_(?:[der]|a[46])?(sn|ns|s|n)?g?$/i;

function stem(key: string): string {
  return key.trim().split(/[\\/]/).pop()!.split('.')[0];
}

export function damageBase(key: string): string {
  return stem(key).replace(suffix, '');
}

export function damageModel(key: string, stage: DamageStage, names: readonly string[]): string | undefined {
  const base = damageBase(key);
  if (!base) return;
  const weather = stem(key).match(suffix)?.[1]?.toLowerCase() ?? '';
  // Civilian and faction buildings use both orders for a winter night.
  const choices = weather.length === 2 ? [weather, weather === 'sn' ? 'ns' : 'sn', 's', 'n', ''] : [weather, ''];
  const prefix = (base + '_' + stage).toLowerCase();
  for (const tail of choices) {
    const match = names.find(n => n.toLowerCase() === prefix + tail);
    if (match) return match;
  }
}
