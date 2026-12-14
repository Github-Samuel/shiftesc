import { describe, expect, it } from 'vitest'
import { HISTORY, appsOf, buildRows, compare, push, single, type Proc, type RowOptions } from './rows'

const proc = (pid: number, name: string, over: Partial<Proc> = {}): Proc => ({
  pid,
  parent: 0,
  name,
  exe: `C:\\Apps\\${name}`,
  cpu: 0,
  mem: 0,
  read: 0,
  write: 0,
  gpu: 0,
  gpu_mem: 0,
  threads: 1,
  ...over,
})

const options = (over: Partial<RowOptions> = {}): RowOptions => ({ filter: '', sort: { key: 'cpu', dir: -1 }, view: 'groups', folds: new Set(), ...over })
const names = (rows: { name: string }[]) => rows.map((r) => r.name)

describe('push', () => {
  it('adds to the end without touching the series it was given', () => {
    const before = [1, 2]
    expect(push(before, 3)).toEqual([1, 2, 3])
    expect(before).toEqual([1, 2])
  })
  it('drops the oldest reading once the series is full', () => {
    const full = Array.from({ length: HISTORY }, (_, i) => i)
    const next = push(full, 999)
    expect(next).toHaveLength(HISTORY)
    expect(next[0]).toBe(1)
    expect(next[HISTORY - 1]).toBe(999)
  })
})

describe('compare', () => {
  const a = single(proc(1, 'b.exe', { cpu: 5 }))
  const b = single(proc(2, 'a.exe', { cpu: 5 }))
  it('breaks ties by name, then pid', () => {
    expect([a, b].sort(compare('cpu', 1)).map((r) => r.pid)).toEqual([2, 1])
    const twin = single(proc(3, 'a.exe', { cpu: 5 }))
    expect([twin, b].sort(compare('cpu', 1)).map((r) => r.pid)).toEqual([2, 3])
  })
  it('reverses with the direction', () => {
    const low = single(proc(1, 'x.exe', { mem: 10 }))
    const high = single(proc(2, 'y.exe', { mem: 20 }))
    expect([low, high].sort(compare('mem', -1)).map((r) => r.pid)).toEqual([2, 1])
    expect([high, low].sort(compare('mem', 1)).map((r) => r.pid)).toEqual([1, 2])
  })
})

describe('buildRows, grouped', () => {
  const procs = [
    proc(10, 'chrome.exe', { cpu: 1, mem: 100, read: 5, write: 7, gpu: 2, gpu_mem: 9, threads: 4 }),
    proc(11, 'Chrome.exe', { cpu: 2, mem: 200, read: 1, write: 1, gpu: 3, gpu_mem: 1, threads: 6 }),
    proc(20, 'notepad.exe', { cpu: 9, mem: 50 }),
  ]

  it('folds same-named processes into one row and adds them up', () => {
    const rows = buildRows(procs, options())
    expect(names(rows)).toEqual(['notepad.exe', 'chrome.exe'])
    const chrome = rows[1]
    expect(chrome).toMatchObject({ key: 'g:chrome.exe', group: true, folds: true, count: 2, cpu: 3, mem: 300, disk: 14, gpu: 5, gpuMem: 10, threads: 10 })
    expect(chrome.pids).toEqual([10, 11])
  })
  it('leaves a process that is alone as a plain row', () => {
    const notepad = buildRows(procs, options())[0]
    expect(notepad).toMatchObject({ key: 'p:20', group: false, folds: false, count: 1, pids: [20] })
  })
  it('lists the members under an opened group, sorted like the rest', () => {
    const rows = buildRows(procs, options({ folds: new Set(['g:chrome.exe']) }))
    expect(rows.map((r) => r.key)).toEqual(['p:20', 'g:chrome.exe', 'p:11', 'p:10'])
    expect(rows[2]).toMatchObject({ child: true, depth: 1 })
  })
  it('gives each member only its own pid, so ending one does not end the group', () => {
    const rows = buildRows(procs, options({ folds: new Set(['g:chrome.exe']) }))
    for (const member of rows.filter((r) => r.child)) expect(member.pids).toEqual([member.pid])
  })
  it('takes the path from a later process when the first has none', () => {
    const rows = buildRows([proc(1, 'svc.exe', { exe: '' }), proc(2, 'svc.exe', { exe: 'C:\\svc.exe' })], options())
    expect(rows[0].exe).toBe('C:\\svc.exe')
  })
  it('does not change the sample it was given', () => {
    const copy = JSON.parse(JSON.stringify(procs))
    buildRows(procs, options({ folds: new Set(['g:chrome.exe']) }))
    expect(procs).toEqual(copy)
  })
})

describe('buildRows, filter', () => {
  const procs = [proc(4, 'System'), proc(44, 'steam.exe'), proc(100, 'four.exe')]
  it('matches part of a name, whatever its case', () => {
    expect(names(buildRows(procs, options({ filter: '  ST ', sort: { key: 'name', dir: 1 } })))).toEqual(['steam.exe', 'System'])
  })
  it('matches a pid only when it is exact', () => {
    expect(buildRows(procs, options({ filter: '4' })).map((r) => r.pid)).toEqual([4])
  })
  it('gives nothing when nothing matches', () => {
    expect(buildRows(procs, options({ filter: 'zzz' }))).toEqual([])
  })
})

describe('buildRows, tree', () => {
  const procs = [
    proc(1, 'explorer.exe'),
    proc(2, 'cmd.exe', { parent: 1, cpu: 1 }),
    proc(3, 'node.exe', { parent: 2 }),
    proc(4, 'git.exe', { parent: 1, cpu: 5 }),
    proc(5, 'orphan.exe', { parent: 999 }),
  ]
  const treeOf = (over: Partial<RowOptions> = {}) => buildRows(procs, options({ view: 'tree', sort: { key: 'pid', dir: 1 }, ...over }))

  it('nests each process under the one that started it', () => {
    expect(treeOf().map((r) => [r.pid, r.depth])).toEqual([
      [1, 0],
      [2, 1],
      [3, 2],
      [4, 1],
      [5, 0],
    ])
  })
  it('marks which rows have something under them', () => {
    expect(
      treeOf()
        .filter((r) => r.folds)
        .map((r) => r.pid),
    ).toEqual([1, 2])
  })
  it('hides everything under a folded branch', () => {
    expect(treeOf({ folds: new Set(['p:1']) }).map((r) => r.pid)).toEqual([1, 5])
  })
  it('sorts children among themselves', () => {
    expect(
      treeOf({ sort: { key: 'cpu', dir: -1 } })
        .filter((r) => r.depth === 1)
        .map((r) => r.pid),
    ).toEqual([4, 2])
  })
  it('treats a process whose parent is gone, or is itself, as a root', () => {
    const rows = buildRows([proc(7, 'self.exe', { parent: 7 }), proc(8, 'lost.exe', { parent: 12345 })], options({ view: 'tree' }))
    expect(rows.every((r) => r.depth === 0 && !r.folds)).toBe(true)
  })
  it('still shows two processes that name each other as parent, once each', () => {
    const rows = buildRows([proc(1, 'root.exe'), proc(2, 'a.exe', { parent: 3 }), proc(3, 'b.exe', { parent: 2 })], options({ view: 'tree', sort: { key: 'pid', dir: 1 } }))
    expect(rows.map((r) => [r.pid, r.depth])).toEqual([
      [1, 0],
      [2, 0],
      [3, 1],
    ])
  })
  it('lists matches flat while filtering, so folded branches cannot hide them', () => {
    const rows = treeOf({ filter: 'node', folds: new Set(['p:1']) })
    expect(rows.map((r) => [r.pid, r.depth])).toEqual([[3, 0]])
  })
})

describe('appsOf', () => {
  it('adds up every process of a program', () => {
    const apps = appsOf([proc(1, 'Code.exe', { cpu: 1, mem: 10, read: 2, write: 3, gpu: 1 }), proc(2, 'code.exe', { cpu: 2, mem: 20, read: 1, write: 1, gpu: 4 }), proc(3, 'dwm.exe', { cpu: 7 })])
    expect(apps).toHaveLength(2)
    expect(apps[0]).toMatchObject({ id: 'code.exe', name: 'Code.exe', pids: [1, 2], cpu: 3, mem: 30, disk: 7, gpu: 5 })
  })
  it('is empty for no processes', () => {
    expect(appsOf([])).toEqual([])
  })
})
