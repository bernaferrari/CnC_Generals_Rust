import {
  ArrowLeftRight,
  BookOpen,
  ChevronDown,
  ChevronRight,
  CircleHelp,
  Coins,
  Crosshair,
  FastForward,
  Flag,
  HeartPulse,
  Lock,
  Map,
  Maximize,
  Minimize,
  Music,
  Pause,
  Play,
  RadioTower,
  RotateCcw,
  Shield,
  SkipForward,
  Star,
  Target,
  Trophy,
  Volume2,
  VolumeX,
  X,
  Zap,
  Check,
  type IconNode,
} from 'lucide'

const symbols = {
  ArrowLeftRight,
  BookOpen,
  ChevronDown,
  ChevronRight,
  CircleHelp,
  Coins,
  Crosshair,
  FastForward,
  Flag,
  HeartPulse,
  Lock,
  Map,
  Maximize,
  Minimize,
  Music,
  Pause,
  Play,
  RadioTower,
  RotateCcw,
  Shield,
  SkipForward,
  Star,
  Target,
  Trophy,
  Volume2,
  VolumeX,
  X,
  Zap,
  Check,
}
export type SymbolName = keyof typeof symbols
export function icon(name: SymbolName, size = 20, solid = false) {
  const shape: IconNode = symbols[name]
  const parts = shape
    .map(
      ([tag, atts]) =>
        '<' +
        tag +
        ' ' +
        Object.entries(atts)
          .map(([k, v]) => k + '="' + v + '"')
          .join(' ') +
        '/>',
    )
    .join('')
  return `<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.35" stroke-linecap="round" stroke-linejoin="round" fill="${solid ? 'currentColor' : 'none'}">${parts}</svg>`
}
export const regions = [
  ['Amber Wells', 'Hold the oasis transmitter long enough to send a call for help.'],
  ['Timberline', 'Follow the reply over the mountain passes and protect the rescue crews.'],
  ['Green Reach', 'Keep the delta ferries moving as the floodwaters rise.'],
  ['Glass Strait', 'Guide the last icebreaker home through a whiteout.'],
  ['Cinder Belt', 'Cut the siege fleet off from its foundries.'],
  ['Violet Hour', 'Bring every relay back online for one last broadcast.'],
]
export const modes = [
  [
    'Campaign',
    'Protect the relay with 20 integrity. A win opens the next road and both local challenges.',
  ],
  [
    'Rush hour',
    'Fast escorts flank your defenses. Convoys arrive closer together. Start with 10 integrity and 60 extra credits.',
  ],
  [
    'Siege',
    'Heavy armor replaces light vehicles. Expect a siege engine every third wave. Start with 12 integrity and 130 extra credits.',
  ],
]
export const guns = [
  [
    'Vulcan',
    'Rapid twin guns. Cheap scout and bike control.',
    'Overclock',
    '54% faster fire',
    'Sabot',
    'Ignore armor and shields',
  ],
  [
    'Mortar',
    'Shells burst in a wide circle. Good against tight groups.',
    'Incendiary',
    'Burn for 3 seconds',
    'Quake',
    '43% wider radius',
  ],
  [
    'Cryo',
    'Freezes groups to 52% speed. Pair with heavy guns.',
    'Brittle',
    'Mark targets for +45% damage',
    'Blizzard',
    'Wider, longer chill',
  ],
  [
    'Railgun',
    'Long range. Pierces armor and shields.',
    'Execute',
    '2.4× damage below 45% HP',
    'Twin bore',
    'Hit a second target',
  ],
  [
    'Tesla',
    'Lightning jumps to two nearby enemies.',
    'Cascade',
    'Two more jumps',
    'Shock',
    'Briefly stun each target',
  ],
  [
    'Rockets',
    'Explosive pods deal 75% more damage to drones.',
    'Cluster',
    'Double the blast radius',
    'Hunter',
    '2× against armor and shields',
  ],
]
export const foes = [
  ['Scout', 'Light jeep. Quick bursts of gunfire handle these.'],
  ['Rider', 'Very fast, little protection. Slow the pack before bends.'],
  ['Tank', 'Shrugs off bullets. Use railguns or Sabot. Costs 3 integrity.'],
  ['Bulwark', 'Projects a shield over nearby allies. Piercing shots bypass it.'],
  ['Mechanic', 'Repairs allies every second. Burst down the convoy.'],
  ['Drone', 'Immune to slowing. Vulnerable to rockets.'],
  ['Jammer', 'Slows nearby turrets. Swap to bring fresh firepower.'],
  ['Behemoth', 'Siege engine. Resists control and costs 10 integrity. Focus strong targets.'],
]
export const mods = [
  ['Hot loads', 'All weapons deal 18% more damage.'],
  ['Spotters', 'Every tower gains 0.75 range.'],
  ['Phase rounds', 'All attacks ignore armor and shields.'],
  ['Flywheel', 'Swapping overdrives guns for 7 seconds instead of 4.'],
  ['Supply line', 'Earn 35 extra credits after each wave.'],
  ['Quick turnaround', 'Strike recharges in 18 seconds instead of 30.'],
  ['Slipstream', 'Swap recharges in 6 seconds instead of 11.'],
  ['Emergency grant', 'Collect 200 credits now.'],
  ['Carpet bomb', 'A wider strike deals 58% more damage.'],
  ['Buyback', 'Gain 80 credits. Sell for full price for the rest of this mission.'],
  ['Thermal shock', 'Deal 35% more damage to slowed targets.'],
  ['Wide net', '25% more blast radius and one extra chain hit.'],
  ['Tank traps', 'Deal 40% more damage to tanks and bosses.'],
  ['Last mile', 'Deal 55% more damage on the final quarter of each route.'],
  ['Speed loaders', 'Reduce reload times by 15%.'],
]
export const priorities = ['First', 'Strong', 'Fast']
export const number = (n: number) => String(n).padStart(2, '0')
export const stars = (rating: number) =>
  `<span class="stars">${[1, 2, 3].map((n) => icon('Star', 18, n <= rating)).join('')}</span>`
