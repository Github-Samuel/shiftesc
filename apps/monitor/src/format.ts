// Turning numbers into the text the window shows. No state, no Tauri, so it can be tested alone.

const units = ['B', 'KB', 'MB', 'GB', 'TB']
export function fmtBytes(n: number): string {
  let i = 0
  let v = n
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024
    i++
  }
  return `${i === 0 ? v.toFixed(0) : v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`
}
export const appName = (name: string) => name.replace(/\.exe$/i, '')
export const fmtRate = (n: number) => (n < 1024 ? '0 KB/s' : `${fmtBytes(n)}/s`)
export const fmtPct = (n: number) => (n < 0.05 ? '0%' : n < 10 ? `${n.toFixed(1)}%` : `${n.toFixed(0)}%`)

/** How long the machine has been up. `now` is in milliseconds, so a caller can pass a clock that ticks. */
export function fmtUptime(bootSeconds: number, now = Date.now()): string {
  const s = Math.max(0, Math.floor(now / 1000 - bootSeconds))
  const d = Math.floor(s / 86400)
  const h = Math.floor((s % 86400) / 3600)
  const m = Math.floor((s % 3600) / 60)
  return d ? `${d}d ${h}h` : h ? `${h}h ${m}m` : `${m}m`
}
