const units = ['bytes', 'KB', 'MB', 'GB', 'TB']

export function fmtSize(n: number): string {
  if (n < 1024) return `${n} ${n === 1 ? 'byte' : 'bytes'}`
  let i = 0
  let v = n
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024
    i++
  }
  return `${v >= 100 ? v.toFixed(0) : v >= 10 ? v.toFixed(1) : v.toFixed(2)} ${units[i]}`
}

const time = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit' })
const dayMonth = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short' })
const full = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'short', year: 'numeric' })
const long = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

let todayStart = 0
let yearStart = 0
function refreshClock() {
  const now = new Date()
  todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  yearStart = new Date(now.getFullYear(), 0, 1).getTime()
}
refreshClock()
setInterval(refreshClock, 60_000)

export function fmtDate(ms: number): string {
  if (!ms) return ''
  if (ms >= todayStart) return `Today ${time.format(ms)}`
  if (ms >= todayStart - 86_400_000) return `Yesterday ${time.format(ms)}`
  if (ms >= yearStart) return `${dayMonth.format(ms)}, ${time.format(ms)}`
  return full.format(ms)
}

export const fmtDateLong = (ms: number) => (ms ? long.format(ms) : '')

export const plural = (n: number, one: string, many = one + 's') => `${n.toLocaleString()} ${n === 1 ? one : many}`

/** Windows errors arrive as "Access is denied. (os error 5)": keep the sentence. */
export const cleanError = (e: unknown) => String(e).replace(/\s*\(os error \d+\)/, '')
