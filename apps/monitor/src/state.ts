import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { batch, createMemo, createSignal } from 'solid-js'
import { settings } from './settings'

export interface Proc {
  pid: number
  parent: number
  name: string
  exe: string
  cpu: number
  mem: number
  read: number
  write: number
  gpu: number
  gpu_mem: number
  threads: number
}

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

export const HISTORY = 90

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

const push = (arr: number[], v: number) => {
  const next = arr.length >= HISTORY ? arr.slice(1) : arr.slice()
  next.push(v)
  return next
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

export type SortKey = 'name' | 'pid' | 'cpu' | 'mem' | 'disk' | 'gpu' | 'threads'

export interface Row {
  key: string
  /** Several same-named processes shown as one. */
  group: boolean
  child: boolean
  /** How far it is nested in the tree view. */
  depth: number
  /** Has rows under it that a click can show or hide. */
  folds: boolean
  name: string
  exe: string
  pid: number
  pids: number[]
  count: number
  cpu: number
  mem: number
  disk: number
  gpu: number
  gpuMem: number
  threads: number
}

export const [sort, setSort] = createSignal<{ key: SortKey; dir: 1 | -1 }>({ key: 'cpu', dir: -1 })
export const [filter, setFilter] = createSignal('')
export const [expanded, setExpanded] = createSignal<Set<string>>(new Set(), { equals: false })
/** Keys of the selected rows. Clicking selects one; Ctrl and Shift add more. */
export const [selection, setSelection] = createSignal<Set<string>>(new Set(), { equals: false })

export function toggleSort(key: SortKey) {
  setSort((s) => (s.key === key ? { key, dir: s.dir === 1 ? -1 : 1 } : { key, dir: key === 'name' ? 1 : -1 }))
}

const compare = (key: SortKey, dir: number) => (a: Row, b: Row) => {
  const c = key === 'name' ? a.name.localeCompare(b.name) : key === 'pid' ? a.pid - b.pid : a[key] - b[key]
  return (c || a.name.localeCompare(b.name) || a.pid - b.pid) * dir
}

const single = (p: Proc): Row => ({
  key: `p:${p.pid}`,
  group: false,
  child: false,
  depth: 0,
  folds: false,
  name: p.name,
  exe: p.exe,
  pid: p.pid,
  pids: [p.pid],
  count: 1,
  cpu: p.cpu,
  mem: p.mem,
  disk: p.read + p.write,
  gpu: p.gpu,
  gpuMem: p.gpu_mem,
  threads: p.threads,
})

/** Same-named processes folded into one row each. */
function grouped(procs: Proc[], by: (a: Row, b: Row) => number, open: Set<string>): Row[] {
  const groups = new Map<string, Row & { members: Row[] }>()
  for (const p of procs) {
    const one = single(p)
    const id = p.name.toLowerCase()
    const g = groups.get(id)
    if (!g) {
      groups.set(id, { ...one, key: `g:${id}`, group: true, folds: true, members: [one] })
    } else {
      g.members.push(one)
      g.pids.push(p.pid)
      g.count++
      g.cpu += p.cpu
      g.mem += p.mem
      g.disk += one.disk
      g.gpu += p.gpu
      g.gpuMem += p.gpu_mem
      g.threads += p.threads
      if (!g.exe) g.exe = p.exe
    }
  }
  const out: Row[] = []
  for (const g of [...groups.values()].sort(by)) {
    if (g.count === 1) {
      out.push(g.members[0])
      continue
    }
    out.push(g)
    if (open.has(g.key)) for (const m of g.members.sort(by)) out.push({ ...m, child: true, depth: 1 })
  }
  return out
}

/** Each process under the one that started it. Folded branches are closed, the rest open. */
function tree(procs: Proc[], by: (a: Row, b: Row) => number, closed: Set<string>): Row[] {
  const known = new Set(procs.map((p) => p.pid))
  const kids = new Map<number, Row[]>()
  const roots: Row[] = []
  for (const p of procs) {
    const row = single(p)
    // Windows reuses process ids, so a parent can be missing or be the process itself.
    if (p.parent && p.parent !== p.pid && known.has(p.parent)) kids.set(p.parent, [...(kids.get(p.parent) ?? []), row])
    else roots.push(row)
  }
  const out: Row[] = []
  const walk = (row: Row, depth: number, seen: Set<number>) => {
    const below = seen.has(row.pid) ? [] : (kids.get(row.pid) ?? [])
    out.push({ ...row, depth, child: depth > 0, folds: below.length > 0 })
    if (!below.length || closed.has(row.key)) return
    seen.add(row.pid)
    for (const kid of below.sort(by)) walk(kid, depth + 1, seen)
  }
  for (const root of roots.sort(by)) walk(root, 0, new Set())
  return out
}

export const rows = createMemo<Row[]>(() => {
  const s = sample()
  if (!s) return []
  const f = filter().trim().toLowerCase()
  const procs = f ? s.procs.filter((p) => p.name.toLowerCase().includes(f) || String(p.pid) === f) : s.procs
  const { key, dir } = sort()
  const by = compare(key, dir)
  // A filtered tree would hide matches inside folded branches, so filtering lists them flat.
  if (settings.view === 'tree') return f ? procs.map(single).sort(by) : tree(procs, by, expanded())
  return grouped(procs, by, expanded())
})

export interface AppUse {
  id: string
  name: string
  exe: string
  pids: number[]
  cpu: number
  mem: number
  disk: number
  gpu: number
}

/** Every running program, its processes added together. Unfiltered. */
export const apps = createMemo<AppUse[]>(() => {
  const groups = new Map<string, AppUse>()
  for (const p of sample()?.procs ?? []) {
    const id = p.name.toLowerCase()
    const g = groups.get(id)
    if (!g) groups.set(id, { id, name: p.name, exe: p.exe, pids: [p.pid], cpu: p.cpu, mem: p.mem, disk: p.read + p.write, gpu: p.gpu })
    else {
      g.pids.push(p.pid)
      g.cpu += p.cpu
      g.mem += p.mem
      g.disk += p.read + p.write
      g.gpu += p.gpu
      if (!g.exe) g.exe = p.exe
    }
  }
  return [...groups.values()]
})

export const totals = createMemo(() => {
  const s = sample()
  return { processes: s?.procs.length ?? 0 }
})

// ---- Formatting --------------------------------------------------------------------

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

export function fmtUptime(bootSeconds: number): string {
  const s = Math.max(0, Math.floor(Date.now() / 1000 - bootSeconds))
  const d = Math.floor(s / 86400)
  const h = Math.floor((s % 86400) / 3600)
  const m = Math.floor((s % 3600) / 60)
  return d ? `${d}d ${h}h` : h ? `${h}h ${m}m` : `${m}m`
}
