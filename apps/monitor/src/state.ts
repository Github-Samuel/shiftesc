import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { batch, createMemo, createSignal } from 'solid-js'
import { settings } from './settings'
import { appsOf, buildRows, push, type AppUse, type Proc, type Row, type SortKey } from './rows'

export * from './format'
export { HISTORY, type AppUse, type Proc, type Row, type SortKey } from './rows'

export interface GpuSample {
  usage: number
  mem_used: number
  mem_total: number
  sensors: { temp: number; fan: number; power: number } | null
}

export interface Sample {
  t: number
  cpu: number
  cores: number[]
  mem_used: number
  mem_total: number
  mem_available: number
  mem_cached: number
  mem_free: number
  swap_used: number
  swap_total: number
  disk_read: number
  disk_write: number
  net_down: number
  net_up: number
  gpu: GpuSample | null
  procs: Proc[]
  /** Pid, name and path of processes new since the last sample. */
  named: [number, string, string][]
}

export interface Machine {
  host: string
  os: string
  cpu: string
  cores: number
  threads: number
  boot: number
  gpu: string
  disks: { mount: string; name: string; total: number; free: number }[]
}

/** A fixed-length series of recent readings, oldest first. */
export interface Series {
  cpu: number[]
  mem: number[]
  read: number[]
  write: number[]
  down: number[]
  up: number[]
  gpu: number[]
  cores: number[][]
}

export const [sample, setSample] = createSignal<Sample | null>(null)
export const [series, setSeries] = createSignal<Series>({ cpu: [], mem: [], read: [], write: [], down: [], up: [], gpu: [], cores: [] })
export const [machine, setMachine] = createSignal<Machine | null>(null)
export const [paused, setPausedSignal] = createSignal(false)
export const [elevated, setElevated] = createSignal(false)

export interface GameState {
  active: boolean
  /** The game that turned it on, when it started by itself. */
  game: string
  suspended: number
}
export const [game, setGame] = createSignal<GameState>({ active: false, game: '', suspended: 0 })
/** Processes this app has suspended, so their rows can say so. */
export const [suspended, setSuspended] = createSignal<Set<number>>(new Set(), { equals: false })

export function setPaused(v: boolean) {
  setPausedSignal(v)
  invoke('set_paused', { paused: v })
}

export async function start() {
  invoke<Machine>('machine').then(setMachine)
  invoke<boolean>('is_elevated').then(setElevated)
  invoke('set_interval', { ms: settings.rate })
  // The backend names each process once; every later sample carries only its numbers.
  let names = new Map<number, [string, string]>()
  await listen<Sample>('sample', (e) => {
    const s = e.payload
    for (const [pid, name, exe] of s.named) names.set(pid, [name, exe])
    const live = new Map<number, [string, string]>()
    s.procs = s.procs.filter((p) => {
      const known = names.get(p.pid)
      if (!known) return false
      p.name = known[0]
      p.exe = known[1]
      live.set(p.pid, known)
      return true
    })
    names = live
    batch(() => {
      setSample(s)
      setSeries((h) => ({
        cpu: push(h.cpu, s.cpu),
        mem: push(h.mem, (s.mem_used / s.mem_total) * 100),
        read: push(h.read, s.disk_read),
        write: push(h.write, s.disk_write),
        down: push(h.down, s.net_down),
        up: push(h.up, s.net_up),
        gpu: push(h.gpu, s.gpu?.usage ?? 0),
        cores: s.cores.map((c, i) => push(h.cores[i] ?? [], c)),
      }))
    })
  })
  invoke('hello')
  // A window opened from the tray starts out marked as hidden.
  invoke('set_hidden', { hidden: document.hidden })
  // Sampling costs processor time, so it slows right down while the window is out of sight.
  document.addEventListener('visibilitychange', () => invoke('set_hidden', { hidden: document.hidden }))
}

// ---- Process table ---------------------------------------------------------------

export const [sort, setSort] = createSignal<{ key: SortKey; dir: 1 | -1 }>({ key: 'cpu', dir: -1 })
export const [filter, setFilter] = createSignal('')
export const [expanded, setExpanded] = createSignal<Set<string>>(new Set(), { equals: false })
/** Keys of the selected rows. Clicking selects one; Ctrl and Shift add more. */
export const [selection, setSelection] = createSignal<Set<string>>(new Set(), { equals: false })

export function toggleSort(key: SortKey) {
  setSort((s) => (s.key === key ? { key, dir: s.dir === 1 ? -1 : 1 } : { key, dir: key === 'name' ? 1 : -1 }))
}

export const rows = createMemo<Row[]>(() => {
  const s = sample()
  return s ? buildRows(s.procs, { filter: filter(), sort: sort(), view: settings.view, folds: expanded() }) : []
})

/** Every running program, its processes added together. Unfiltered. */
export const apps = createMemo<AppUse[]>(() => appsOf(sample()?.procs ?? []))

export const totals = createMemo(() => {
  const s = sample()
  return { processes: s?.procs.length ?? 0 }
})
