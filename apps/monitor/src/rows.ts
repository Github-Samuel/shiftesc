// The process table's rows, built from one sample. No state, no Tauri, so it can be tested alone.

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

export const HISTORY = 90

/** Adds a reading to a series, dropping the oldest once it is full. */
export const push = (arr: number[], v: number) => {
  const next = arr.length >= HISTORY ? arr.slice(1) : arr.slice()
  next.push(v)
  return next
}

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

export const compare = (key: SortKey, dir: number) => (a: Row, b: Row) => {
  const c = key === 'name' ? a.name.localeCompare(b.name) : key === 'pid' ? a.pid - b.pid : a[key] - b[key]
  return (c || a.name.localeCompare(b.name) || a.pid - b.pid) * dir
}

export const single = (p: Proc): Row => ({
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
export function grouped(procs: Proc[], by: (a: Row, b: Row) => number, open: Set<string>): Row[] {
  const groups = new Map<string, Row & { members: Row[] }>()
  for (const p of procs) {
    const one = single(p)
    const id = p.name.toLowerCase()
    const g = groups.get(id)
    if (!g) {
      // Its own list of pids: the group's grows, the first member's must not.
      groups.set(id, { ...one, pids: [p.pid], key: `g:${id}`, group: true, folds: true, members: [one] })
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
export function tree(procs: Proc[], by: (a: Row, b: Row) => number, closed: Set<string>): Row[] {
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
  // Reused ids can make two processes each other's parent. Nothing in such a loop hangs off a
  // root, so the first of them is cut loose and listed as one.
  const reached = new Set<number>()
  const reach = (pid: number) => {
    if (reached.has(pid)) return
    reached.add(pid)
    for (const kid of kids.get(pid) ?? []) reach(kid.pid)
  }
  for (const root of roots) reach(root.pid)
  for (const stray of procs.filter((p) => !reached.has(p.pid)).sort((a, b) => by(single(a), single(b)))) {
    if (reached.has(stray.pid)) continue
    kids.set(
      stray.parent,
      (kids.get(stray.parent) ?? []).filter((k) => k.pid !== stray.pid),
    )
    reach(stray.pid)
    walk(single(stray), 0, new Set())
  }
  return out
}

export interface RowOptions {
  filter: string
  sort: { key: SortKey; dir: 1 | -1 }
  view: 'groups' | 'tree'
  /** Opened groups in the groups view, folded branches in the tree. */
  folds: Set<string>
}

/** The rows to show: filtered, sorted, then folded by name or nested under what started them. */
export function buildRows(all: Proc[], o: RowOptions): Row[] {
  const f = o.filter.trim().toLowerCase()
  const procs = f ? all.filter((p) => p.name.toLowerCase().includes(f) || String(p.pid) === f) : all
  const by = compare(o.sort.key, o.sort.dir)
  // A filtered tree would hide matches inside folded branches, so filtering lists them flat.
  if (o.view === 'tree') return f ? procs.map(single).sort(by) : tree(procs, by, o.folds)
  return grouped(procs, by, o.folds)
}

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

/** Every running program, its processes added together. */
export function appsOf(procs: Proc[]): AppUse[] {
  const groups = new Map<string, AppUse>()
  for (const p of procs) {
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
}
