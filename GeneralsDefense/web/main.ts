import '@fontsource/barlow-condensed/latin-700.css'
import '@fontsource/barlow-condensed/latin-800.css'
import '@fontsource/ibm-plex-sans/latin-500.css'
import '@fontsource/ibm-plex-sans/latin-700.css'
import '../../Switchback/web/style.css'
import './command.css'
import { Radio } from '../../Switchback/web/audio'
import { Progress } from '../../Switchback/web/progress'
import { el, hud, text, toolbox, updateHud } from '../../Switchback/web/hud'
import * as panels from '../../Switchback/web/panels'
import { icon } from '../../Switchback/web/catalog'
import type { Aim, Mission, Point } from '../../Switchback/web/types'
import { Stage } from './stage'
import { Effects } from './effects'
import {
  briefing,
  pics,
  request,
  towers,
  units,
  type Start,
  type Update,
  type Order,
  type Catalog,
} from './operation'

function fail(error: unknown) {
  console.error(error)
  el('boot').hidden = false
  text('status', error instanceof Error ? error.message : 'Unable to load the Generals host.')
  const reload = document.createElement('button')
  reload.className = 'action gold'
  reload.textContent = 'Reconnect'
  reload.onclick = () => location.reload()
  el('status').after(reload)
}

async function run() {
  const [entries, prices, ranges] = await request<Catalog>('catalog')
  const store = new Progress('generals-defense.v1.')
  const radio = new Radio()
  radio.enabled = store.get('audio') !== 'off'
  radio.music = store.get('music') !== 'off'
  const canvas = el<HTMLCanvasElement>('game')
  const stage = await Stage.create(canvas, el('engine'))
  const fx = new Effects(el('paint'), stage)
  let current: Update, map: Mission
  let speed = 1,
    focus = -1,
    gun = -1,
    hover = -1,
    swap = -1,
    tool = '',
    pointer: Point | null = null
  let region = 0,
    mode = 0,
    screen = '',
    toast = 0,
    clock = 0,
    previous = 0
  let loading = false,
    waiting = false,
    dirty = true,
    session = 0
  const stack: string[] = []
  const orders: Order[] = []
  const quote = {
    price: (i: number) => current.shop[i][0],
    refund: (i: number) => current.shop[i][1],
    radius: (i: number) => current.shop[i][2],
  }
  function notify(value: string) {
    text('message', value)
    clearTimeout(toast)
    toast = window.setTimeout(() => text('message', ''), 2400)
  }
  async function open(mission: number, variant: number, restart = false) {
    if (!store.open(mission, variant) || loading) return
    loading = true
    session++
    waiting = false
    orders.length = 0
    el('boot').hidden = false
    text('status', 'Deploying to ' + entries[mission][2] + '…')
    const key = store.slot(mission, variant)
    const save = restart ? '' : store.get(key)
    let data: Start
    try {
      data = await request<Start>('open', { mission, mode: variant, save })
    } catch (error) {
      if (!save || !(error instanceof Error) || error.message !== 'Invalid checkpoint') throw error
      data = await request<Start>('open', { mission, mode: variant, save: '' })
      notify('The saved checkpoint could not be read. Restarted this mission.')
    }
    current = data.update
    map = data.map
    map.brief = briefing(map)
    store.set('last', mission + '.' + variant)
    store.set(key, current.save)
    hud(map, variant, pics, prices, towers, 'Generals Defense')
    el('header').title = data.world.mapName
    stage.load(data.world, map, data.origin, data.scale)
    fx.reset(map)
    stack.length = 0
    pointer = null
    hover = -1
    clock = 0
    reset()
    resize()
    show('')
    previous = performance.now()
    el('boot').hidden = true
    loading = false
    if (!store.saved) notify('Browser storage unavailable. This tab will keep your progress.')
  }
  function resize() {
    if (!map) return
    stage.resize(
      el('header').getBoundingClientRect().bottom + 5,
      innerHeight - el('dock').getBoundingClientRect().top + 12,
    )
    fx.resize()
    Array.from(el('sites').children).forEach((button, i) => {
      const [x, y] = stage.project(map.pads[i])
      Object.assign((button as HTMLElement).style, { left: x + 'px', top: y + 'px' })
    })
    positionMenu()
    dirty = true
  }
  function positionMenu() {
    if (!current.state.towers[focus]) return
    const [x, y] = stage.project(map.pads[focus])
    const box = el('toolbox')
    const left =
      x < innerWidth / 2
        ? Math.min(innerWidth - box.offsetWidth - 8, x + 55)
        : Math.max(8, x - box.offsetWidth - 55)
    const top = Math.max(
      8,
      Math.min(y - box.offsetHeight / 2, el('dock').getBoundingClientRect().top - box.offsetHeight - 10),
    )
    Object.assign(box.style, { left: left + 'px', top: top + 'px' })
  }
  function show(name: string) {
    const s = current.state
    if (!name && s.phase === 'Draft') name = 'draft'
    if (!name && ['Lost', 'Won'].includes(s.phase)) name = 'end'
    if (name === 'atlas' && screen !== 'atlas') {
      region = map.biome
      mode = s.mode
    }
    screen = name
    const root = el('modal')
    el('hud').inert = !!name
    switch (name) {
      case 'pause':
        root.innerHTML = panels.pausePanel(
          map,
          s,
          radio.music,
          !!document.fullscreenElement,
          store.saved,
        )
        break
      case 'atlas':
        root.innerHTML = panels.campaign(entries, store, region, mode, map.id)
        break
      case 'intel':
        root.innerHTML = panels.intel(map, s, pics, units)
        break
      case 'guide':
        root.innerHTML = panels.manual(pics, towers, units)
        break
      case 'licenses':
        root.innerHTML = panels.licenses(el('notices').innerHTML)
        break
      case 'draft':
        root.innerHTML = panels.draft(s)
        break
      case 'end':
        root.innerHTML = panels.summary(map, s, current.rating, entries.length)
        break
      case 'confirm':
        root.innerHTML = panels.confirmation()
        break
      default:
        root.innerHTML = ''
    }
    root.querySelector('button')?.focus({ preventScroll: true })
    previous = performance.now()
    dirty = true
  }
  function refresh() {
    const s = current.state
    updateHud(map, s, prices, gun, tool, speed)
    el('sound').innerHTML = icon(radio.enabled ? 'Volume2' : 'VolumeX', 22)
    el('sound').setAttribute('aria-pressed', String(radio.enabled))
    let hint = ''
    if (tool === 'strike') hint = 'Designate a target on the road'
    else if (tool === 'swap')
      hint = swap < 0 ? 'Select a defense to move' : 'Choose a second site to transfer or swap'
    else if (gun >= 0) hint = towers[gun][0] + '  /  Choose a build site'
    else if (focus >= 0 && !s.towers[focus]) hint = 'Site secured  /  Choose a defense'
    else if (focus < 0 && !s.towers.some(Boolean))
      hint = map.id ? map.brief : 'Choose a defense and deploy it on a + site'
    else if (focus < 0 && s.phase === 'Plan') hint = 'Next convoy  /  ' + map.waves[s.wave].name
    else if (s.phase === 'Active' && map.id === 0 && s.wave === 0 && !s.swaps)
      hint = 'Swap two defenses to double their fire rate for 4 seconds'
    text('hint', hint)
    const html = toolbox(quote, s, focus, towers)
    if (el('toolbox').innerHTML !== html) el('toolbox').innerHTML = html
    positionMenu()
    canvas.style.cursor = tool === 'strike' ? 'crosshair' : hover >= 0 ? 'pointer' : 'default'
    dirty = true
  }
  function reset() {
    gun = focus = swap = -1
    tool = ''
    refresh()
  }
  // Serialize user commands with frame batches. Late replies from an older
  // operation must never write into the current checkpoint.
  async function pump() {
    if (loading || waiting || !current) return
    const order = orders.shift()
    const steps =
      order || screen || current.state.phase !== 'Active' ? 0 : Math.min(15, Math.floor(clock))
    if (!order && !steps) return
    clock -= steps
    waiting = true
    const stamp = session
    const before = current.state
    const update = await request<Update>('turn', { revision: current.frame.worldRevision, steps, order })
    if (stamp !== session) return
    current = update
    waiting = false
    const s = current.state
    if (update.accepted === false) notify('Order unavailable')
    else if (order) {
      if (['build', 'upgrade'].includes(order[0])) radio.build()
      if (['start', 'pick'].includes(order[0])) radio.launch()
    }
    radio.events(s.events)
    fx.add(s.events)
    if (update.save) store.set(store.slot(map.id, s.mode), update.save)
    if (before.phase !== s.phase) {
      if (s.phase === 'Won') store.finish(map.id, s.mode, current.rating)
      if (s.phase === 'Plan' && before.phase === 'Active')
        notify('Sector clear   +' + (s.mods.includes(4) ? 95 : 60) + ' credits')
      clock = 0
      reset()
      if (!screen || s.phase !== 'Active') {
        stack.length = 0
        show('')
      }
    } else if (order || s.cash !== before.cash || s.life !== before.life) refresh()
    else updateHud(map, s, prices, gun, tool, speed)
    if (orders.length) await pump()
  }
  function send(op: string, a = 0, b = 0, p: Point = [0, 0]) {
    orders.push([op, a, b, p[0], p[1]])
    pump().catch(fail)
  }
  function build(index: number, kind: number) {
    if (current.state.cash < prices[kind]) {
      notify('Insufficient credits')
      return
    }
    send('build', index, kind)
    reset()
  }
  function site(i: number) {
    if (i < 0) {
      reset()
      return
    }
    const t = current.state.towers[i]
    if (tool === 'strike') {
      send('strike', 0, 0, map.pads[i])
      reset()
    } else if (tool === 'swap') {
      if (swap === i) {
        reset()
        return
      }
      if (swap < 0) {
        if (!t) {
          notify('Select an occupied site first')
          return
        }
        swap = i
        refresh()
      } else {
        send('swap', swap, i)
        reset()
      }
    } else if (gun >= 0 && !t) build(i, gun)
    else {
      const next = i === focus ? -1 : i
      reset()
      focus = next
      refresh()
    }
  }
  function act(op: string, i = 0) {
    if (loading) return
    const s = current.state
    if (op !== 'sound') {
      radio.unlock()
      radio.click()
    }
    switch (op) {
      case 'pause':
      case 'guide':
      case 'intel':
      case 'atlas':
      case 'confirm':
      case 'licenses':
        if (screen) stack.push(screen)
        show(op)
        break
      case 'close':
        show(stack.pop() ?? '')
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
        if (i === map.id && mode === s.mode && !['Won', 'Lost'].includes(s.phase)) {
          stack.length = 0
          show('')
        } else open(i, mode).catch(fail)
        break
      case 'next':
        open(map.id + 1, 0).catch(fail)
        break
      case 'restart':
      case 'retry':
        open(map.id, s.mode, op === 'restart').catch(fail)
        break
      case 'music':
        radio.music = !radio.music
        store.set('music', radio.music ? 'on' : 'off')
        radio.update()
        show('pause')
        break
      case 'sound':
        radio.enabled = !radio.enabled
        store.set('audio', radio.enabled ? 'on' : 'off')
        radio.unlock()
        radio.update()
        refresh()
        break
      case 'fullscreen':
        void (
          document.fullscreenElement
            ? document.exitFullscreen()
            : document.documentElement.requestFullscreen()
        )
          .then(() => show('pause'))
          .catch(() => notify('Fullscreen unavailable'))
        break
      case 'speed':
        speed = (speed % 3) + 1
        refresh()
        break
      case 'start':
        if (s.phase === 'Active') show('intel')
        else if (!s.towers.some(Boolean)) notify('Deploy a defense first')
        else send(op)
        break
      case 'gun': {
        if (focus >= 0 && !s.towers[focus]) {
          build(focus, i)
          break
        }
        if (s.cash < prices[i]) {
          notify('Need ' + (prices[i] - s.cash) + ' more credits')
          break
        }
        const next = gun === i ? -1 : i
        reset()
        gun = next
        refresh()
        break
      }
      case 'pad':
        site(i)
        break
      case 'swap':
      case 'strike': {
        if (tool === op) {
          reset()
          break
        }
        if (op === 'strike' && s.phase !== 'Active') {
          notify('Strike becomes available in combat')
          break
        }
        if (op === 'swap' && !s.towers.some(Boolean)) {
          notify('Deploy a defense to transfer it')
          break
        }
        if (op === 'strike' ? s.strike_cd : s.swap_cd) {
          notify('Recharging…')
          break
        }
        const start = s.towers[focus] ? focus : -1
        reset()
        tool = op
        if (tool === 'swap') swap = start
        refresh()
        break
      }
      case 'pick':
        send(op, i)
        break
      case 'target':
        send(op, focus, (s.towers[focus]!.priority + 1) % 3)
        break
      case 'upgrade':
        send(op, focus, i)
        break
      case 'sell':
        send(op, focus)
        reset()
        break
      case 'cancel':
        reset()
        break
    }
  }
  const [mission, variant] = store.get('last').split('.').map(Number)
  if (entries[mission] && [0, 1, 2].includes(variant) && store.open(mission, variant))
    await open(mission, variant)
  else await open(0, 0)
  window.addEventListener('resize', resize)
  canvas.addEventListener('pointermove', (e) => {
    if (screen || loading) return
    if (tool === 'strike') pointer = stage.ground(e.clientX, e.clientY)
    hover = stage.pick(e.clientX, e.clientY, current.state)
    canvas.style.cursor = tool === 'strike' ? 'crosshair' : hover >= 0 ? 'pointer' : 'default'
  })
  canvas.addEventListener('pointerleave', () => {
    pointer = null
    hover = -1
  })
  canvas.addEventListener('click', (e) => {
    if (screen || loading) return
    radio.unlock()
    if (tool === 'strike') {
      send('strike', 0, 0, stage.ground(e.clientX, e.clientY))
      reset()
    } else site(stage.pick(e.clientX, e.clientY, current.state))
  })
  document.addEventListener('click', (e) => {
    const node = (e.target as HTMLElement).closest<HTMLButtonElement>('[data-op]')
    if (node && !node.disabled) {
      if (e.detail > 0) node.blur()
      act(node.dataset.op!, Number(node.dataset.i ?? 0))
    } else if (e.target === el('modal')) act('close')
  })
  document.addEventListener('contextmenu', (e) => {
    e.preventDefault()
    act(screen ? 'close' : 'cancel')
  })
  document.addEventListener('keydown', (e) => {
    if (loading || e.altKey || e.ctrlKey || e.metaKey || e.repeat) return
    const key = e.key.toLowerCase()
    if (key === 'escape') act(screen ? 'close' : gun >= 0 || tool || focus >= 0 ? 'cancel' : 'pause')
    else if (key === ' ') {
      e.preventDefault()
      if (screen === 'pause') act('close')
      else if (!screen) act(current.state.phase === 'Active' ? 'pause' : 'start')
    } else if (!screen) {
      if (/^[1-6]$/.test(key)) act('gun', +key - 1)
      const op = ({ q: 'swap', e: 'strike', i: 'intel', f: 'speed' } as Record<string, string>)[key]
      if (op) act(op)
    }
  })
  document.addEventListener('visibilitychange', () => {
    if (document.hidden && !screen && current.state.phase === 'Active') show('pause')
    previous = performance.now()
    radio.update()
  })
  function animate(time: number) {
    requestAnimationFrame(animate)
    if (loading || (screen && !dirty)) return
    const dt = screen ? 0 : Math.min(0.5, Math.max(0, (time - previous) / 1000))
    previous = time
    const s = current.state
    if (s.phase === 'Active' && !screen) clock = Math.min(30, clock + dt * speed * 30)
    pump().catch(fail)
    const pad = tool === 'strike' ? -1 : focus >= 0 ? focus : hover
    const radius =
      tool === 'strike'
        ? s.mods.includes(8)
          ? 4
          : 3.1
        : pad < 0
          ? 0
          : s.towers[pad]
            ? quote.radius(pad)
            : gun < 0
              ? 0
              : ranges[gun] + (s.mods.includes(1) ? 0.75 : 0)
    const aim: Aim = { pad, preview: gun, radius, swap, strike: tool === 'strike' ? pointer : null }
    stage.draw(current.frame, s, aim, dt, speed)
    fx.draw(s, aim, dt)
    dirty = false
  }
  requestAnimationFrame(animate)
}
run().catch(fail)
