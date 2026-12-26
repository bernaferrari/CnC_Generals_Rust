import { foes, guns, icon, modes, mods, number, regions, stars, type SymbolName } from './catalog'
import type { Entry, Frame, Mission, Wave } from './types'
import type { Progress } from './progress'

export const button = (op: string, label: string, name: SymbolName, style = '') =>
  `<button class="action ${style}" data-op="${op}">${icon(name)}${label}</button>`

export const closeButton = `<button class="square close" data-op="close" aria-label="Close">${icon('X')}</button>`
function panel(eyebrow: string, title: string, body: string, cls = '', close = true) {
  return `<section class="panel ${cls}" role="dialog" aria-modal="true" aria-label="${title}">
    ${close ? closeButton : ''}<small>${eyebrow}</small><h1>${title}</h1>${body}</section>`
}

function mini(entry: Entry) {
  const [, biome, , , , roads, pads] = entry
  const bg = ['#a36940', '#487255', '#227769', '#6d94b5', '#994939', '#614e86'][biome]
  return `<svg class="mini" viewBox="0 0 32 18" style="background-color:${bg}" aria-hidden="true">
    ${roads.map((road) => `<polyline points="${road.map((p) => p.join(',')).join(' ')}" fill="none" stroke="#ffe7b6" stroke-linejoin="round" stroke-linecap="round" stroke-width="1.35"/>`).join('')}
    ${pads.map(([x, y]) => `<circle cx="${x}" cy="${y}" r=".69" stroke="#83fff2" stroke-width=".27" fill="#12262f"/>`).join('')}</svg>`
}

export function campaign(
  entries: Entry[],
  progress: Progress,
  region: number,
  mode: number,
  id: number,
) {
  const count = entries.reduce((n, [i]) => n + progress.stars(i, mode), 0)
  const maps = entries.filter((e) => e[1] === region)
  const cards = maps
    .map((entry) => {
      const [i, , name, , waves] = entry
      const locked = !progress.open(i, mode)
      const rating = progress.stars(i, mode)
      const saved = progress.get(progress.slot(i, mode))
      return `<button class="operation ${i === id ? 'here' : ''}" ${locked ? 'disabled' : ''} data-op="map" data-i="${i}">
      ${mini(entry)}
      <span class="op-meta"><small>${number(i + 1)} &nbsp; / &nbsp; ${waves} waves</small>
      <strong>${name}</strong><span>${locked ? icon('Lock', 16) : rating ? stars(rating) : saved ? 'Resume' : 'Deploy ' + icon('ChevronRight', 14)}</span></span>
      </button>`
    })
    .join('')
  return panel(
    `Switchback &nbsp; / &nbsp; ${count} of ${entries.length * 3} stars`,
    'Operations',
    `
    <div class="tabs">${modes.map(([name], i) => `<button data-op="mode" data-i="${i}" class="${mode === i ? 'on' : ''}">${name}</button>`).join('')}</div>
    <p>${modes[mode][1]}</p>
    <div class="tabs regions">${regions.map(([name], i) => `<button data-op="region" data-i="${i}" class="${region === i ? 'on' : ''}"><b>${number(i + 1)}</b> <span>${name}</span></button>`).join('')}</div>
    <h2>${regions[region][0]}</h2><p>${regions[region][1]}</p>
    <div class="operations">${cards}</div>
    <p>${mode ? 'Win the local campaign mission to unlock its challenges.' : 'Finish a mission to unlock the next road.'} Checkpoints are saved at wave start on this device.</p>`,
    'wide',
  )
}

export function pausePanel(
  map: Mission,
  s: Frame,
  music: boolean,
  fullscreen: boolean,
  storage: boolean,
) {
  return panel(
    `${modes[s.mode][0]} / ${number(map.id + 1)} · Game paused`,
    map.name,
    `
    <p>${map.brief}</p>
    <div class="actions">
      ${button('close', 'Resume', 'Play', 'gold')}
      ${button('atlas', 'Operations', 'Map')}
      ${button('guide', 'Field manual', 'BookOpen')}
      ${button('music', 'Music ' + (music ? 'on' : 'off'), 'Music')}
      ${document.fullscreenEnabled ? button('fullscreen', fullscreen ? 'Exit fullscreen' : 'Fullscreen', fullscreen ? 'Minimize' : 'Maximize') : ''}
      ${button('confirm', 'Restart mission', 'RotateCcw')}
    </div>
    <p>${storage ? 'Returning later restores the latest planning phase.' : 'Browser storage is unavailable. Progress lasts for this tab only.'}</p>
  `,
  )
}

export function confirmation() {
  return panel(
    'Restart mission',
    'Start over?',
    `<p>This clears the current defense and its checkpoint. Your best star rating stays.</p>
    <div class="actions">${button('restart', 'Restart', 'RotateCcw', 'gold')}${button('close', 'Cancel', 'X')}</div>`,
  )
}

export function draft(s: Frame) {
  return panel(
    `Wave ${s.wave} secure · Field upgrades`,
    'Pick a supply drop',
    `
    <p>Choose one effect for the rest of this mission.</p>
    <div class="draft">${s.choices
      .map(
        (
          i,
        ) => `<button data-op="pick" data-i="${i}">${icon(i % 3 === 0 ? 'Zap' : i % 3 === 1 ? 'Target' : 'RadioTower', 30)}
      <strong>${mods[i][0]}</strong><span>${mods[i][1]}</span></button>`,
      )
      .join('')}</div>`,
    'wide',
    false,
  )
}

export function summary(map: Mission, s: Frame, rating: number, total: number) {
  const win = s.phase === 'Won'
  const next = win && s.mode === 0 && map.id < total - 1
  const finale = win && s.mode === 0 && map.id === total - 1
  return panel(
    `${map.name} / ${modes[s.mode][0]}`,
    win ? (finale ? 'Signal restored' : 'Relay secured') : 'Relay lost',
    `
    ${win ? stars(rating) : ''}
    <p>${win ? (finale ? 'The last transmitter lights up. Every shelter can hear the broadcast.' : rating === 3 ? 'Perfect defense. The relay took no damage.' : rating === 2 ? 'Keep the relay untouched for a third star.' : 'Lose at most 4 integrity for a second star.') : 'The convoy broke through on wave ' + (s.wave + 1) + '. Retry from the last planning phase or rebuild from scratch.'}</p>
    <div class="stats">${[
      [s.kills, 'Eliminated'],
      [s.swaps, 'Swaps'],
      [s.strikes, 'Strikes'],
      [s.leaks, 'Damage'],
    ]
      .map(([n, t]) => `<span><strong>${n}</strong>${t}</span>`)
      .join('')}</div>
    <div class="actions">
      ${next ? button('next', 'Next mission', 'SkipForward', 'gold') : ''}
      ${!win ? button('retry', 'Retry wave', 'RotateCcw', 'gold') : ''}
      ${button('atlas', 'Operations', 'Map', win && !next ? 'gold' : '')}
      ${button('restart', win ? 'Play again' : 'Restart mission', 'RotateCcw')}
    </div>
    ${win && !s.mode ? '<p>Rush hour and Siege are available for this map in Operations.</p>' : ''}`,
    '',
    false,
  )
}

export function composition(wave: Wave, kinds = 8) {
  const counts = Array(kinds).fill(0) as number[]
  for (const spawn of wave.spawns) counts[spawn.kind]++
  return counts
}
export function intel(map: Mission, s: Frame, pics: string[], enemies = foes) {
  const waves = map.waves.slice(s.wave, s.wave + 3)
  return panel(
    `${regions[map.biome][0]} · ${map.name}`,
    'Convoy intel',
    `
    <p>${map.brief}</p>
    ${waves
      .map(
        (w, i) => `<h2>Wave ${i + s.wave + 1} &nbsp; / &nbsp; ${w.name}</h2>
      <div class="convoy">${composition(w, enemies.length)
        .map((n, k) =>
          n ? `<div><img src="${pics[k + 6]}" alt=""><b>${n} × ${enemies[k][0]}</b></div>` : '',
        )
        .join('')}</div>`,
      )
      .join('')}
    ${s.mods.length ? `<h2>Field upgrades</h2>${s.mods.map((n) => `<p><b>${mods[n][0]}</b> &nbsp; ${mods[n][1]}</p>`).join('')}` : ''}
    <div class="actions">${button('guide', 'Field manual', 'BookOpen')}${button('close', 'Return', 'Check', 'gold')}</div>`,
    'wide',
  )
}

export function manual(
  pics: string[],
  weapons = guns,
  enemies = foes,
  options?: { title: string; build: string; keys: string },
) {
  return panel(
    (options?.title ?? 'Switchback') + ' / How to play',
    'Field manual',
    `
    <p>Keep the relay standing. Convoys follow the arrows. Each leak costs integrity. A clean defense earns three stars, up to four damage earns two, and any other win earns one.</p>
    <div class="guide">
      <p><b>Build</b> &nbsp; ${options?.build ?? 'Select a weapon and tap a + pad, or pick a pad first.'} Select a tower to upgrade, specialize, change targets or sell. Full refunds before wave one, then 75%.</p>
      <p><b>Swap</b> &nbsp; Tap two sites to move or trade towers. Free in planning. During combat both guns fire at double speed for 4 seconds. Recharges in 11 seconds.</p>
      <p><b>Strike</b> &nbsp; During combat, mark a cluster of vehicles for an instant blast. Recharges in 30 seconds. Both powers reset every wave.</p>
      <p><b>Scout</b> &nbsp; Open the wave counter to inspect the next three convoys and your upgrades. Choose a supply drop after every third nonfinal wave.</p>
    </div>
    <h2>Controls</h2><p>1–6 weapons · Q swap · E strike · ${options?.keys ?? ''}Space launch or pause · F speed · I intel · Esc or right-click to cancel. Use Tab to focus a pad and Enter to select it.</p>
    <h2>Weapons</h2>${list(weapons, pics)}
    <h2>Convoys</h2>${list(enemies, pics.slice(6))}
    <div class="actions">${button('licenses', 'Third-party notices', 'BookOpen')}</div>`,
    'wide',
  )
}
export function licenses(notices: string) {
  return panel(
    'Switchback / Credits',
    'Third-party notices',
    `<pre class="notices">${notices}</pre>`,
    'wide',
  )
}
function list(items: string[][], pics: string[]) {
  return `<div class="guide">${items.map(([name, desc], i) => `<div class="listing"><img src="${pics[i]}" alt=""><p><b>${name}</b> &nbsp; ${desc}</p></div>`).join('')}</div>`
}
