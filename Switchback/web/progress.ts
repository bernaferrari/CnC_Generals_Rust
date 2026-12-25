// One checkpoint per operation and ruleset. A replay cannot overwrite a best rating.
export class Progress {
  constructor(private prefix = 'switchback.v1.') {}
  private memory = new Map<string, string>()
  saved = true
  get(key: string) {
    try {
      return this.memory.get(key) ?? localStorage.getItem(this.prefix + key) ?? ''
    } catch {
      this.saved = false
      return this.memory.get(key) ?? ''
    }
  }
  set(key: string, value: string) {
    this.memory.set(key, value)
    try {
      if (value) localStorage.setItem(this.prefix + key, value)
      else localStorage.removeItem(this.prefix + key)
    } catch {
      this.saved = false
    }
  }
  stars(id: number, mode = 0) {
    return Number(this.get('stars.' + id + '.' + mode)) || 0
  }
  open(id: number, mode: number) {
    return mode > 0 ? this.stars(id) > 0 : id === 0 || this.stars(id - 1) > 0
  }
  slot(id: number, mode: number) {
    return 'save.' + id + '.' + mode
  }
  finish(id: number, mode: number, stars: number) {
    this.set('stars.' + id + '.' + mode, String(Math.max(stars, this.stars(id, mode))))
    this.set(this.slot(id, mode), '')
  }
}
