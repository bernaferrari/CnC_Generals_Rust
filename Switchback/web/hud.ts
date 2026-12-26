import { guns, icon, modes, number, priorities, type SymbolName } from './catalog'
import type { Frame, Mission } from './types'
import { closeButton } from './panels'
import logo from '../mark.svg?inline'

export const el = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T
export const text = (id: string, value: string | number) => {
  if (el(id).textContent !== String(value)) el(id).textContent = String(value)
}

function control(op: string, label: string, symbol: SymbolName) {
  return `<button class="square" data-op="${op}" aria-label="${label}" title="${label}" id="${op}">${icon(symbol, 22)}</button>`
}
export function ability(op: string, label: string, key: string, symbol: SymbolName) {
  return `<button id="${op}" data-op="${op}" class="ability" aria-label="${label}">
    <span class="skill-icon">${icon(symbol, 30)}<em id="${op}cd"></em></span>
    <span>${label}</span><kbd>${key}</kbd></button>`
}

export function hud(
  map: Mission,
  mode: number,
  pics: string[],
  prices: number[],
  weapons = guns,
  title = 'Switchback',
  extraAbilities = '',
) {
  el('hud').innerHTML = `
  <header id="header">
    <button class="plate location" data-op="atlas" title="Operations">
      <img src="${logo}" alt="">
      <span><small>${title}${mode ? ' / ' + modes[mode][0] : ''}</small><strong>${number(map.id + 1)} &nbsp;${map.name}</strong></span>
      ${icon('ChevronDown', 18)}
    </button>
    <div class="plate resources">
      <div class="shield" title="Relay integrity">${icon('Shield', 24, true)}<strong id="life"></strong></div>
      <div class="money" title="Credits">${icon('Coins', 25)}<strong id="cash"></strong></div>
      <button data-op="intel" title="Convoy intel" aria-label="Wave intel">
        ${icon('Flag', 21, true)}<span>Wave</span><strong id="wave"></strong><span class="slash">/ ${map.waves.length}</span>
        <i id="meter"></i>
      </button>
    </div>
    <div class="plate controls">
      ${control('guide', 'Field manual', 'BookOpen')}
      ${control('sound', 'Sound', 'Volume2')}
      <button data-op="speed" id="speed" title="Game speed (F)">1×</button>
      ${control('pause', 'Pause (Space)', 'Pause')}
    </div>
  </header>
  <div id="sites">${map.pads.map((_, i) => `<button aria-label="Pad ${i + 1}" data-op="pad" data-i="${i}"></button>`).join('')}</div>
  <div id="toolbox"></div>
  <footer id="dock">
    <div id="hint"></div>
    <div class="plate skills">
      ${ability('swap', 'Swap', 'Q', 'ArrowLeftRight')}
      ${ability('strike', 'Strike', 'E', 'Crosshair')}${extraAbilities}
    </div>
    <div class="plate rack">
      ${weapons
        .map(
          ([name, desc], i) => `
      <button data-op="gun" data-i="${i}" id="gun${i}" aria-label="${name}, ${prices[i]} credits">
        <kbd>${i + 1}</kbd>
        <img alt="" draggable="false" src="${pics[i]}">
        <b>${name}</b>
        <span>${icon('Coins', 14)}${prices[i]}</span>
        <div class="tip">${desc}</div>
      </button>`,
        )
        .join('')}
    </div>
    <button id="launch" class="gold" data-op="start">
      <span class="launch-label">${icon('Play', 20, true)}<strong id="launchText">Start wave</strong></span>
      <span id="coming"></span>
    </button>
  </footer>`
}

export function updateHud(
  map: Mission,
  s: Frame,
  cost: number[],
  gun: number,
  skill: string,
  speed: number,
) {
  const active = s.phase === 'Active'
  const wave = map.waves[Math.min(map.waves.length - 1, s.wave)]
  const remaining = wave.spawns.length - s.cursor + s.units.length
  text('wave', Math.min(s.wave + 1, map.waves.length))
  text('cash', s.cash)
  text('life', s.life)
  text('speed', speed + '×')
  text('launchText', active ? 'Wave intel' : 'Start wave')
  text('coming', active ? remaining + ' remaining' : wave.spawns.length + ' hostiles')
  el('launch').classList.toggle('live', active)
  el('meter').style.width = (active ? 100 * (1 - remaining / wave.spawns.length) : 0) + '%'
  for (const [op, cd] of [
    ['swap', s.swap_cd],
    ['strike', s.strike_cd],
  ] as const) {
    const node = el(op)
    node.classList.toggle('on', skill === op)
    node.classList.toggle('cool', cd > 0 || (op === 'strike' && !active))
    text(op + 'cd', cd ? Math.ceil(cd / 30) + 's' : '')
  }
  cost.forEach((v, i) => {
    el('gun' + i).classList.toggle('poor', s.cash < v)
    el('gun' + i).classList.toggle('on', i === gun)
  })
}

export interface PriceBook {
  price(pad: number): number
  refund(pad: number): number
  radius(pad: number): number
}

export function toolbox(battle: PriceBook, s: Frame, pad: number, weapons = guns, actions = '') {
  const t = s.towers[pad]
  if (!t) return ''
  const [name, desc, a, ad, b, bd] = weapons[t.kind]
  const price = battle.price(pad)
  const choice = (
    i: number,
    title: string,
    detail: string,
  ) => `<button data-op="upgrade" class="upgrade" data-i="${i}" ${price > s.cash ? 'disabled' : ''}>
    <span><b>${title}</b><span>${detail}</span></span><strong>${icon('Coins', 15)}${price}</strong></button>`
  return `<section class="plate tower-menu">${closeButton.replace('data-op="close"', 'data-op="cancel"')}
    <small>Level ${t.level} · ${t.kills} kills · Range ${battle.radius(pad).toFixed(1)}</small><h2>${t.branch ? [a, b][t.branch - 1] : name}</h2>
    <p>${t.branch ? [ad, bd][t.branch - 1] : desc}</p>
    ${t.level === 1 ? choice(0, 'Upgrade', '+85% power and more range') : t.level === 2 ? choice(1, a, ad) + choice(2, b, bd) : ''}
    ${actions}<div class="row"><button data-op="target" title="Cycle target priority">${icon('Target', 16)}${priorities[t.priority]}</button>
    <button data-op="sell">Sell ${icon('Coins', 14)}${battle.refund(pad)}</button></div></section>`
}
