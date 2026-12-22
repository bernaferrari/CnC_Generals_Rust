import { generated, parseTrace, maxBytes, type Trace } from './format/trace.ts'
import { sample } from './playback/sample.ts'
import { createWorld } from './three/world.ts'

const el = (id: string) => document.getElementById(id)!
const slider = el('tick') as HTMLInputElement
const file = el('file') as HTMLInputElement
function report(error: unknown) {
  el('error').hidden = false
  el('error').textContent = error instanceof Error ? error.message : String(error)
}

async function start() {
  let pending = 0
  function invalidate() {
    if (!pending) pending = requestAnimationFrame(render)
  }
  const world = await createWorld(document.querySelector('canvas')!, invalidate)
  el('backend').textContent = world.backend
  let trace: Trace,
    first = 0,
    last = 0,
    tick = 0,
    request = 0
  let running = false,
    origin = 0,
    elapsedStart = 0
  function seek(value: number, play = false) {
    tick = Math.min(last, Math.max(first, value))
    origin = performance.now()
    elapsedStart = tick
    running = play
    invalidate()
    el('play').textContent = running ? 'Pause' : 'Play'
  }
  function load(data: Trace, demo: boolean) {
    world.fit(data)
    trace = data
    first = data.frames[0].frame
    last = data.frames.at(-1)!.frame
    slider.min = String(first)
    slider.max = String(last)
    el('error').hidden = true
    el('source').textContent = demo ? 'Generated fixture' : 'Gameplay trace · v2'
    el('title').textContent = data.scenario
    seek(first, demo)
  }
  el('open').onclick = () => file.click()
  file.onchange = async () => {
    const choice = file.files?.[0]
    if (!choice) return
    file.value = ''
    const token = ++request
    try {
      if (choice.size > maxBytes) throw Error('Choose a JSON trace up to 32 MiB.')
      const text = await choice.text()
      if (token === request) load(parseTrace(JSON.parse(text)), false)
    } catch (error) {
      if (token === request) report(error)
    }
  }
  el('demo').onclick = () => {
    request++
    load(generated(), true)
  }
  el('reset').onclick = () => world.fit(trace)
  el('play').onclick = () => seek(tick >= last ? first : tick, !running)
  el('back').onclick = () => seek(Math.ceil(tick) - 1)
  el('next').onclick = () => seek(Math.floor(tick) + 1)
  slider.oninput = () => seek(slider.valueAsNumber)
  load(generated(), true)
  function render(now: number) {
    pending = 0
    if (running) {
      tick = elapsedStart + Math.max(0, now - origin) * 0.03
      if (tick >= last) seek(last)
    }
    const frame = sample(trace, tick)
    const value = String(Math.floor(tick))
    if (slider.value !== value) slider.value = value
    const text = value + ' / ' + last
    if (el('counter').textContent !== text) {
      el('counter').textContent = text
    }
    const description = frame.objects.length + ' objects · 30 Hz'
    if (el('metadata').textContent !== description) el('metadata').textContent = description
    world.draw(frame)
    if (running) invalidate()
  }
  window.addEventListener('pagehide', (event) => {
    if (event.persisted) return
    cancelAnimationFrame(pending)
    world.dispose()
  })
}
start().catch(report)
