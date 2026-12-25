import '@fontsource/barlow-condensed/latin-700.css'
import '@fontsource/barlow-condensed/latin-800.css'
import '@fontsource/ibm-plex-sans/latin-500.css'
import '@fontsource/ibm-plex-sans/latin-700.css'
import './style.css'
import init, { Battle, atlas } from '../pkg/switchback'
import type { Aim, Entry, Frame, Mission, Point } from './types'
import { Stage } from './scene'
import { Radio } from './audio'
import { Progress } from './progress'
import { guns, icon } from './catalog'
import { el, hud, text, toolbox, updateHud } from './hud'
import * as panels from './panels'

async function boot() {
  await init()
  const [entries, cost, range]: [Entry[], number[], number[]] = JSON.parse(atlas())
  const store = new Progress()
  const sound = new Radio()
  sound.enabled = store.get('sound') !== 'off'
  sound.music = store.get('music') !== 'off'
  const stage = new Stage(el('game'), el('paint'))
  let battle: Battle, map: Mission, s: Frame
  let speed = 1,
    modal = '',
    region = 0,
    mode = 0
  let gun = -1,
    selected = -1,
    hover = -1,
    skill = '',
    swap = -1,
    pointer: Point | null = null
  let timer = 0,
    accum = 0,
    last = performance.now()
  let animation: number | undefined
  const previous: string[] = []
  function schedule() {
    if (animation === undefined && !document.hidden) animation = requestAnimationFrame(loop)
  }
  function message(str: string) {
    text('message', str)
    window.clearTimeout(timer)
    timer = window.setTimeout(() => text('message', ''), 2300)
  }
  function soundIcon() {
    el('sound').innerHTML = icon(sound.enabled ? 'Volume2' : 'VolumeX', 22)
    el('sound').setAttribute('aria-pressed', String(sound.enabled))
  }
  function load(id: number, m: number, restart = false) {
    if (!entries[id] || !store.open(id, m)) return
    battle?.free()
    battle = new Battle(id, m)
    const slot = store.slot(id, m)
    const save = store.get(slot)
    if (!restart && save && !battle.restore(save))
      message('This checkpoint is incompatible. Starting fresh.')
    map = JSON.parse(battle.map_json())
    s = JSON.parse(battle.frame())
    store.set('last', id + '.' + m)
    store.set(slot, battle.checkpoint())
    stage.load(map)
    hud(map, m, stage.portraits, cost)
    cancel()
    soundIcon()
    hover = -1
    pointer = null
    accum = 0
    previous.length = 0
    resize()
    show('')
    if (!store.saved) message('Storage unavailable. Progress lasts for this tab only.')
    last = performance.now()
  }
  function resize() {
    stage.resize(
      el('header').getBoundingClientRect().bottom + 5,
      innerHeight - el('dock').getBoundingClientRect().top + 12,
    )
    Array.from(el('sites').children).forEach((child, i) => {
      const [x, y] = stage.project(map.pads[i])
      Object.assign((child as HTMLElement).style, { left: x + 'px', top: y + 'px' })
    })
    positionMenu()
    schedule()
  }
  function positionMenu() {
    if (selected < 0 || !s.towers[selected]) return
    const tool = el('toolbox'),
      [x, y] = stage.project(map.pads[selected])
    const w = tool.offsetWidth,
      h = tool.offsetHeight
    const left = x < innerWidth / 2 ? Math.min(x + 52, innerWidth - w - 10) : Math.max(10, x - w - 52)
    const top = Math.max(8, Math.min(y - h / 2, el('dock').getBoundingClientRect().top - h - 10))
    Object.assign(tool.style, { left: left + 'px', top: top + 'px' })
  }
  function close() {
    show(previous.pop() ?? '')
  }
  function show(name: string) {
    if (!name) {
      if (s.phase === 'Draft') name = 'draft'
      if (s.phase === 'Won' || s.phase === 'Lost') name = 'end'
    }
    if (name === 'atlas' && modal !== 'atlas') {
      mode = s.mode
      region = map.biome
    }
    if (!name || !modal) last = performance.now()
    modal = name
    el('hud').inert = !!name
    const target = el('modal')
    switch (name) {
      case 'pause':
        target.innerHTML = panels.pausePanel(
          map,
          s,
          sound.music,
          !!document.fullscreenElement,
          store.saved,
        )
        break
      case 'atlas':
        target.innerHTML = panels.campaign(entries, store, region, mode, map.id)
        break
      case 'intel':
        target.innerHTML = panels.intel(map, s, stage.portraits)
        break
      case 'guide':
        target.innerHTML = panels.manual(stage.portraits)
        break
      case 'licenses':
        target.innerHTML = panels.licenses(el('notices').innerHTML)
        break
      case 'confirm':
        target.innerHTML = panels.confirmation()
        break
      case 'draft':
        target.innerHTML = panels.draft(s)
        break
      case 'end':
        target.innerHTML = panels.summary(map, s, battle.rating(), entries.length)
        break
      default:
        target.innerHTML = ''
    }
    if (name) target.querySelector('button')?.focus({ preventScroll: true })
    else schedule()
  }
  function refresh(menu = true) {
    updateHud(map, s, cost, gun, skill, speed)
    const notices: string[] = []
    if (skill === 'swap')
      notices.push(swap < 0 ? 'Select a tower to transfer' : 'Choose another pad to move or swap')
    else if (skill === 'strike') notices.push('Target the road to call a strike')
    else if (gun >= 0) notices.push(guns[gun][0] + '  /  Choose a build pad')
    else if (selected >= 0 && !s.towers[selected]) notices.push('Pad selected  /  Choose a weapon')
    else if (selected < 0 && !s.towers.some(Boolean))
      notices.push(map.id === 0 ? 'Pick a weapon and place it on a + pad' : map.brief)
    else if (selected < 0 && s.phase === 'Plan' && map.id === 0 && s.wave === 0)
      notices.push('Select a tower to upgrade, or start the wave')
    else if (selected < 0 && s.phase === 'Plan' && s.wave > 0)
      notices.push(`Up next  /  ${map.waves[s.wave].name}`)
    else if (
      selected < 0 &&
      s.phase === 'Active' &&
      map.id === 0 &&
      s.wave === 0 &&
      s.swaps === 0 &&
      s.towers.filter(Boolean).length > 1
    )
      notices.push('Swap two towers to double their fire rate for 4s')
    text('hint', notices[0] ?? '')
    if (menu) {
      el('toolbox').innerHTML = toolbox(battle, s, selected)
      positionMenu()
    }
    el('game').style.cursor = skill === 'strike' ? 'crosshair' : hover >= 0 ? 'pointer' : 'default'
  }
  function cancel() {
    gun = selected = swap = -1
    skill = ''
    refresh()
  }
  function sync(action = false) {
    const before = s
    s = JSON.parse(battle.frame())
    if (s.events.length) {
      stage.events(s)
      sound.events(s.events)
    }
    if (s.phase !== before.phase || action) {
      const checkpoint = battle.checkpoint()
      if (checkpoint) store.set(store.slot(map.id, s.mode), checkpoint)
    }
    if (s.phase !== before.phase) {
      cancel()
      if (s.phase === 'Won') store.finish(map.id, s.mode, battle.rating())
      if (s.phase === 'Plan' && before.phase === 'Active')
        message('Wave secure   +' + (s.mods.includes(4) ? 95 : 60) + ' credits')
      show('')
    } else if (
      action ||
      s.cash !== before.cash ||
      s.life !== before.life ||
      s.cursor !== before.cursor ||
      Math.ceil(s.swap_cd / 30) !== Math.ceil(before.swap_cd / 30) ||
      Math.ceil(s.strike_cd / 30) !== Math.ceil(before.strike_cd / 30)
    ) {
      refresh(action || s.cash !== before.cash)
    }
  }
  function send(op: string, a = 0, b = 0, p: Point = [0, 0]) {
    if (!battle.order(op, a, b, ...p)) {
      message('Order unavailable')
      return false
    }
    if (op === 'build' || op === 'upgrade') {
      stage.deploy(a, op === 'upgrade')
      sound.build()
    }
    if (op === 'start' || op === 'pick') sound.launch()
    sync(true)
    return true
  }
  function build(index: number, kind: number) {
    if (s.cash < cost[kind]) {
      message('Need ' + (cost[kind] - s.cash) + ' more credits')
      return
    }
    if (send('build', index, kind)) cancel()
  }
  function site(i: number) {
    if (i < 0) {
      cancel()
      return
    }
    if (skill === 'strike') {
      if (send('strike', 0, 0, map.pads[i])) cancel()
    } else if (skill === 'swap') {
      if (swap === i) {
        cancel()
        return
      }
      if (swap < 0) {
        if (!s.towers[i]) {
          message('Start with an occupied pad')
          return
        }
        swap = i
        refresh()
      } else if (send('swap', swap, i)) cancel()
    } else if (gun >= 0 && !s.towers[i]) build(i, gun)
    else {
      const next = selected === i ? -1 : i
      cancel()
      selected = next
      refresh()
    }
  }
  function act(op: string, i = 0) {
    if (op !== 'sound') {
      sound.unlock()
      sound.click()
    }
    switch (op) {
      case 'pause':
      case 'guide':
      case 'atlas':
      case 'intel':
      case 'confirm':
      case 'licenses':
        if (modal) previous.push(modal)
        show(op)
        break
      case 'close':
        close()
        break
      case 'mode':
        mode = i
        show('atlas')
        break
      case 'region':
        region = i
        show('atlas')
        break
      case 'map':
        if (i === map.id && mode === s.mode && s.phase !== 'Won' && s.phase !== 'Lost') {
          previous.length = 0
          show('')
        } else load(i, mode)
        break
      case 'restart':
        load(map.id, s.mode, true)
        break
      case 'retry':
        load(map.id, s.mode)
        break
      case 'next':
        load(map.id + 1, 0)
        break
      case 'pick':
        send(op, i)
        break
      case 'speed':
        speed = (speed % 3) + 1
        refresh(false)
        break
      case 'sound':
        sound.enabled = !sound.enabled
        store.set('sound', sound.enabled ? 'on' : 'off')
        sound.unlock()
        sound.update()
        soundIcon()
        break
      case 'music':
        sound.music = !sound.music
        store.set('music', sound.music ? 'on' : 'off')
        sound.update()
        show('pause')
        break
      case 'fullscreen':
        void (
          document.fullscreenElement
            ? document.exitFullscreen()
            : document.documentElement.requestFullscreen()
        )
          .then(() => show('pause'))
          .catch(() => message('Fullscreen unavailable'))
        break
      case 'start':
        if (s.phase === 'Active') show('intel')
        else if (!s.towers.some(Boolean)) message('Build a tower before launching')
        else send('start')
        break
      case 'gun':
        if (selected >= 0 && !s.towers[selected]) {
          build(selected, i)
          break
        }
        if (s.cash < cost[i]) {
          message('Need ' + (cost[i] - s.cash) + ' more credits')
          break
        }
        {
          const next = gun === i ? -1 : i
          cancel()
          gun = next
          refresh()
        }
        break
      case 'pad':
        site(i)
        break
      case 'cancel':
        cancel()
        break
      case 'swap':
      case 'strike': {
        if (skill === op) {
          cancel()
          break
        }
        if (op === 'strike' && s.phase !== 'Active') {
          message('Strike becomes available in combat')
          break
        }
        if (op === 'swap' && !s.towers.some(Boolean)) {
          message('Build a tower to swap it')
          break
        }
        if (op === 'swap' ? s.swap_cd : s.strike_cd) {
          message('Recharging…')
          break
        }
        const origin = s.towers[selected] ? selected : -1
        cancel()
        skill = op
        if (op === 'swap') swap = origin
        refresh()
        break
      }
      case 'sell':
        if (send('sell', selected)) cancel()
        break
      case 'target':
        send('target', selected, (s.towers[selected]!.priority + 1) % 3)
        break
      case 'upgrade':
        send('upgrade', selected, i)
        break
    }
  }
  const canvas = el<HTMLCanvasElement>('game')
  canvas.addEventListener('pointermove', (e) => {
    if (modal) return
    pointer = stage.ground(e.clientX, e.clientY)
    const hit = stage.pick(e.clientX, e.clientY, s)
    if (hit !== hover) {
      hover = hit
      refresh(false)
    }
  })
  canvas.addEventListener('pointerleave', () => {
    hover = -1
    pointer = null
  })
  canvas.addEventListener('click', (e) => {
    if (modal) return
    sound.unlock()
    if (skill === 'strike') {
      if (send('strike', 0, 0, stage.ground(e.clientX, e.clientY))) cancel()
    } else site(stage.pick(e.clientX, e.clientY, s))
  })
  document.addEventListener('click', (e) => {
    const target = e.target as HTMLElement
    const node = target.closest<HTMLButtonElement>('[data-op]')
    if (node && !node.disabled) {
      if (e.detail > 0) node.blur()
      act(node.dataset.op!, Number(node.dataset.i ?? 0))
    } else if (target === el('modal') && modal) close()
  })
  document.addEventListener('contextmenu', (e) => {
    e.preventDefault()
    if (modal) close()
    else cancel()
  })
  document.addEventListener('keydown', (e) => {
    if (e.altKey || e.metaKey || e.ctrlKey || e.repeat) return
    const k = e.key.toLowerCase()
    if (k === 'escape') {
      if (modal) close()
      else if (skill || gun >= 0 || selected >= 0) cancel()
      else show('pause')
      return
    }
    if (k === ' ' && (!modal || modal === 'pause')) {
      e.preventDefault()
      if (modal === 'pause') show('')
      else if (!modal) act(s.phase === 'Active' ? 'pause' : 'start')
      return
    }
    if (modal) return
    if ('123456'.includes(k) && k.length === 1) act('gun', +k - 1)
    else if (k === 'q') act('swap')
    else if (k === 'e') act('strike')
    else if (k === 'f') act('speed')
    else if (k === 'i') act('intel')
  })
  window.addEventListener('resize', resize)
  document.addEventListener('visibilitychange', () => {
    if (document.hidden && !modal && s.phase === 'Active') show('pause')
    last = performance.now()
    sound.update()
    if (!modal) schedule()
  })
  const [id, m] = store.get('last').split('.').map(Number)
  if (entries[id] && [0, 1, 2].includes(m) && store.open(id, m)) load(id, m)
  else load(0, 0)
  function loop(now: number) {
    animation = undefined
    if (document.hidden) return
    const dt = Math.min(0.5, Math.max(0, (now - last) / 1000))
    last = now
    if (!modal && s.phase === 'Active') {
      accum += dt * speed * 30
      const ticks = Math.floor(accum)
      if (ticks) {
        accum -= ticks
        battle.advance(ticks)
        sync()
      }
    }
    const pad = skill === 'strike' ? -1 : selected >= 0 ? selected : hover
    const radius =
      skill === 'strike'
        ? s.mods.includes(8)
          ? 4
          : 3.1
        : pad < 0
          ? 0
          : s.towers[pad]
            ? battle.radius(pad)
            : gun >= 0
              ? range[gun] + (s.mods.includes(1) ? 0.75 : 0)
              : 0
    const aim: Aim = { pad, preview: gun, radius, swap, strike: skill === 'strike' ? pointer : null }
    stage.draw(s, aim, modal ? 0 : dt)
    if (!modal) schedule()
  }
  schedule()
  el('boot').remove()
}
boot().catch((e) => {
  console.error(e)
  text('boot', 'Switchback could not start. Check that WebGL 2 is enabled and reload.')
})
