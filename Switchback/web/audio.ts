import soundtrack from './audio/relay.mp3'
import type { Shot } from './types'

// Short game cues. Limit each effect independently when many turrets fire at once.
export class Radio {
  private ctx?: AudioContext
  private noise?: AudioBuffer
  private last = new Map<number, number>()
  private theme = new Audio(soundtrack)
  private active = false
  enabled = true
  music = true
  constructor() {
    this.theme.loop = true
    this.theme.volume = 0.48
  }
  unlock() {
    if (!this.enabled) return
    if (!this.ctx && window.AudioContext) {
      const c = (this.ctx = new AudioContext())
      this.noise = c.createBuffer(1, c.sampleRate, c.sampleRate)
      const data = this.noise.getChannelData(0)
      for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1
    }
    if (this.ctx?.state === 'suspended') void this.ctx.resume()
    this.active = true
    this.update()
  }
  update() {
    if (this.enabled && this.active && this.music && !document.hidden)
      void this.theme.play().catch(() => {})
    else this.theme.pause()
  }
  private cue(start: number, end: number, duration: number, volume: number, hiss = 0) {
    const c = this.ctx
    if (!c || !this.enabled) return
    const now = c.currentTime
    const gain = c.createGain()
    gain.gain.setValueAtTime(0.001, now)
    gain.gain.linearRampToValueAtTime(volume, now + 0.006)
    gain.gain.exponentialRampToValueAtTime(0.0001, now + duration)
    gain.connect(c.destination)
    const source = c.createOscillator()
    source.frequency.setValueAtTime(start, now)
    source.frequency.exponentialRampToValueAtTime(end, now + duration * 0.85)
    source.connect(gain)
    source.start()
    source.stop(now + duration)
    if (hiss && this.noise) {
      const noise = c.createBufferSource()
      noise.buffer = this.noise
      const filter = c.createBiquadFilter()
      filter.frequency.value = hiss
      noise.connect(filter).connect(gain)
      noise.start(now, Math.random() * 0.2, duration)
    }
  }
  click() {
    this.cue(740, 390, 0.074, 0.05, 2300)
  }
  build() {
    this.cue(210, 58, 0.28, 0.2, 3500)
  }
  launch() {
    this.cue(120, 520, 0.42, 0.12, 900)
  }
  events(shots: Shot[]) {
    for (const [k] of shots) {
      const time = performance.now()
      if (time - (this.last.get(k) ?? 0) < 90) continue
      this.last.set(k, time)
      if (k === 8 || k === 7) this.cue(132, 27, 0.77, 0.36, 1200)
      else if (k === 6) this.cue(108, 28, 0.32, 0.1, 1800)
      else if (k === 9) this.cue(320, 1190, 0.33, 0.09, 2200)
      else if (k === 1 || k === 5) this.cue(92, 41, 0.26, 0.12, 1050)
      else if (k === 0) this.cue(167, 69, 0.12, 0.076, 4100)
      else if (k < 6) this.cue(k === 3 ? 1400 : 640, 103, 0.19, 0.046, 2200)
    }
  }
}
