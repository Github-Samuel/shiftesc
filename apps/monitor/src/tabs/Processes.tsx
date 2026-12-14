import { invoke } from '@tauri-apps/api/core'
import { For, Index, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup, onMount } from 'solid-js'
import { setSettings, settings, type Column } from '../settings'
import {
  appName,
  expanded,
  filter,
  fmtBytes,
  fmtPct,
  fmtRate,
  fmtUptime,
  machine,
  paused,
  rows,
  sample,
  selection,
  series,
  setExpanded,
  setPaused,
  setSelection,
  setSuspended,
  sort,
  suspended,
  toggleSort,
  totals,
  type Row,
  type SortKey,
} from '../state'
import { AppIcon, Graph, I, confirm, copy, freeMemory, freeing, menu, openMenu, say, setConfirm, type MenuEntry } from '../ui'

const ROW = 32

const COLUMNS: { id: Column; label: string; width: string }[] = [
  { id: 'pid', label: 'PID', width: '76px' },
  { id: 'cpu', label: 'Processor', width: '100px' },
  { id: 'mem', label: 'Memory', width: '172px' },
  { id: 'gpu', label: 'Graphics', width: '96px' },
  { id: 'disk', label: 'Disk', width: '100px' },
  { id: 'threads', label: 'Threads', width: '84px' },
]

interface Details {
  exe: string
  cmd: string
  cwd: string
  started: number
  parent: number
  parent_name: string
  threads: number
  handles: number
  priority: string
  modules: string[]
  connections: { local: string; remote: string; state: string }[]
}

/** What an action applies to: one row, or everything selected rolled into one. */
interface Target {
  name: string
  pids: number[]
  count: number
  /** Several different rows rolled together, so `name` already says how many. */
  rolled: boolean
}

const since = (seconds: number) => {
  const d = new Date(seconds * 1000)
  const today = d.toDateString() === new Date().toDateString()
  return `${today ? 'Today' : d.toLocaleDateString([], { day: 'numeric', month: 'short' })} at ${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`
}

export function Processes() {
  const [showCores, setShowCores] = createSignal(false)
  const [showDetails, setShowDetails] = createSignal(false)
  const [top, setTop] = createSignal(0)
  const [height, setHeight] = createSignal(500)
  let scroller!: HTMLDivElement
  /** Where a Shift-click range starts. */
  let anchor: string | null = null

  const range = createMemo(() => ({
    first: Math.max(0, Math.floor(top() / ROW) - 5),
    last: Math.min(rows().length, Math.ceil((top() + height()) / ROW) + 5),
  }))
  const visible = createMemo(() => rows().slice(range().first, range().last))
  const maxMem = createMemo(() => rows().reduce((m, r) => (r.child ? m : Math.max(m, r.mem)), 1))
  const picked = createMemo(() => rows().filter((r) => selection().has(r.key)))
  /** The one selected row, when exactly one is. */
  const current = createMemo(() => (picked().length === 1 ? picked()[0] : null))
  // With the details open there is only room for the columns that identify a process.
  const shownColumns = createMemo(() =>
    COLUMNS.filter((c) => settings.columns[c.id] && (c.id !== 'gpu' || sample()?.gpu) && (!showDetails() || ['pid', 'cpu', 'mem'].includes(c.id))),
  )
  const template = () => ['minmax(170px, 1fr)', ...shownColumns().map((c) => c.width)].join(' ')
  const has = (id: Column) => shownColumns().some((c) => c.id === id)

  const target = (row?: Row): Target => {
    const list = row && !selection().has(row.key) ? [row] : picked().length ? picked() : row ? [row] : []
    if (list.length === 1) return { name: appName(list[0].name), pids: list[0].pids, count: list[0].count, rolled: false }
    const pids = [...new Set(list.flatMap((r) => r.pids))]
    return { name: `${pids.length} processes`, pids, count: pids.length, rolled: true }
  }
  const isSuspended = (pids: number[]) => pids.length > 0 && pids.every((pid) => suspended().has(pid))
  const isExcluded = (row: Row) => settings.exclude.includes(row.name.toLowerCase())

  async function end(t: Target, tree: boolean) {
    try {
      const n = await invoke<number>('end_processes', { pids: t.pids, tree })
      say(n === 1 ? `Ended ${t.name}.` : `Ended ${n} processes.`)
    } catch (e) {
      say(`Couldn't end ${t.name}: ${String(e).trim() || 'access denied'}. Windows protects some processes.`, true)
    }
  }

  function askEnd(t: Target, tree: boolean) {
    if (!t.pids.length) return
    if (t.count === 1 && !tree && !settings.confirmEnd) return end(t, false)
    setConfirm({
      title: tree ? `End ${t.name} and everything it started?` : t.count === 1 || t.rolled ? `End ${t.name}?` : `End all ${t.count} ${t.name} processes?`,
      body: 'Anything unsaved in them is lost.',
      action: tree ? 'End process tree' : t.count === 1 ? 'End task' : `End ${t.count} processes`,
      danger: true,
      run: () => end(t, tree),
    })
  }

  async function suspend(t: Target, on: boolean) {
    try {
      await invoke('set_suspended', { pids: t.pids, suspended: on })
      setSuspended((s) => {
        for (const pid of t.pids) on ? s.add(pid) : s.delete(pid)
        return s
      })
      say(on ? `${t.name} is suspended. It uses no processor until you resume it.` : `${t.name} is running again.`)
    } catch (e) {
      say(`Couldn't ${on ? 'suspend' : 'resume'} ${t.name}: ${e}.`, true)
    }
  }

  async function efficiency(t: Target, on: boolean) {
    try {
      await invoke('set_efficiency', { pids: t.pids, on })
      say(on ? `${t.name} is in efficiency mode: low priority, and it no longer pushes the processor to full speed.` : `${t.name} runs at full speed again.`)
    } catch (e) {
      say(`Couldn't change ${t.name}: ${e}.`, true)
    }
  }

  function toggleExcluded(row: Row) {
    const id = row.name.toLowerCase()
    const off = isExcluded(row)
    setSettings('exclude', (list) => (off ? list.filter((x) => x !== id) : [...list, id]))
    say(off ? `The Cleaner trims ${appName(row.name)} again.` : `The Cleaner now leaves ${appName(row.name)} alone.`)
  }

  const searchOnline = (row: Row) => invoke('open_url', { url: `https://www.google.com/search?q=${encodeURIComponent(`${row.name} process what is it`)}` }).catch((e) => say(String(e), true))

  function rowMenu(row: Row): MenuEntry[] {
    const t = target(row)
    const many = t.pids.length > row.pids.length
    const priority = (level: string, label: string): MenuEntry => ({
      label: `Priority: ${label}`,
      run: () =>
        Promise.all(t.pids.map((pid) => invoke('set_priority', { pid, level })))
          .then(() => say(`${t.name} now runs at ${label.toLowerCase()} priority.`))
          .catch((e) => say(`Couldn't change priority: ${e}`, true)),
    })
    return [
      { label: t.count > 1 ? `End all ${t.count}` : 'End task', danger: true, run: () => askEnd(t, false) },
      { label: 'End process tree', danger: true, run: () => askEnd(t, true) },
      isSuspended(t.pids) ? { label: 'Resume', run: () => void suspend(t, false) } : { label: 'Suspend', run: () => void suspend(t, true) },
      { label: 'Efficiency mode: on', run: () => void efficiency(t, true) },
      { label: 'Efficiency mode: off', run: () => void efficiency(t, false) },
      {},
      { label: many ? 'Free their memory' : 'Free its memory', run: () => void freeMemory(t) },
      ...(many
        ? []
        : [
            { label: isExcluded(row) ? 'Let the Cleaner trim it' : 'Keep the Cleaner off it', run: () => toggleExcluded(row) },
            {},
            {
              label: 'Details',
              run: () => {
                setSelection(new Set([row.key]))
                setShowDetails(true)
              },
            },
            ...(row.exe
              ? [
                  { label: 'Show file location', run: () => void invoke('reveal', { path: row.exe }) },
                  { label: 'Copy path', run: () => void copy(row.exe, 'Path') },
                  { label: 'Properties', run: () => void invoke('show_properties', { path: row.exe }) },
                ]
              : []),
            ...(row.count === 1 ? [{ label: 'Copy PID', run: () => void copy(String(row.pid), 'PID') }] : []),
            { label: 'Search online', run: () => void searchOnline(row) },
          ]),
      {},
      priority('high', 'High'),
      priority('above', 'Above normal'),
      priority('normal', 'Normal'),
      priority('below', 'Below normal'),
      priority('low', 'Low'),
    ]
  }

  const toggleFold = (key: string) =>
    setExpanded((s) => {
      if (!s.delete(key)) s.add(key)
      return s
    })
  /** In the tree, the set holds folded branches. In groups, it holds opened ones. */
  const isOpen = (row: Row) => expanded().has(row.key) !== (settings.view === 'tree')

  function setView(view: 'groups' | 'tree') {
    setExpanded(new Set<string>())
    setSettings('view', view)
  }

  function select(e: PointerEvent, row: Row) {
    if (e.button === 2 && selection().has(row.key)) return
    const list = rows()
    if (e.shiftKey && anchor) {
      const a = list.findIndex((r) => r.key === anchor)
      const b = list.findIndex((r) => r.key === row.key)
      if (a >= 0 && b >= 0) return setSelection(new Set(list.slice(Math.min(a, b), Math.max(a, b) + 1).map((r) => r.key)))
    }
    anchor = row.key
    if (e.ctrlKey) {
      setSelection((s) => {
        if (!s.delete(row.key)) s.add(row.key)
        return s
      })
    } else setSelection(new Set([row.key]))
  }

  function onKey(e: KeyboardEvent) {
    if (confirm() || menu() || e.altKey) return
    if ((e.target as HTMLElement).tagName === 'INPUT') return
    const list = rows()
    if (e.ctrlKey) {
      if (e.key.toLowerCase() === 'a') {
        e.preventDefault()
        setSelection(new Set(list.map((r) => r.key)))
      }
      return
    }
    const at = current() ? list.findIndex((r) => r.key === current()!.key) : -1
    const move = (to: number) => {
      e.preventDefault()
      const next = Math.max(0, Math.min(list.length - 1, to))
      if (!list[next]) return
      anchor = list[next].key
      setSelection(new Set([list[next].key]))
      const y = next * ROW
      if (y < scroller.scrollTop) scroller.scrollTop = y
      else if (y + ROW > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = y + ROW - scroller.clientHeight
    }
    const row = list[at]
    if (e.key === 'ArrowDown') move(at + 1)
    else if (e.key === 'ArrowUp') move(at < 0 ? 0 : at - 1)
    else if (e.key === 'Home') move(0)
    else if (e.key === 'End') move(list.length - 1)
    else if (e.key === 'Escape') (showDetails() ? setShowDetails(false) : setSelection(new Set<string>()))
    else if (e.key === ' ') (e.preventDefault(), setPaused(!paused()))
    else if (e.key === 'Delete') askEnd(target(), false)
    else if (row && e.key === 'Enter' && !row.folds) setShowDetails(true)
    else if (row?.folds && (e.key === 'ArrowRight' || e.key === 'ArrowLeft' || e.key === 'Enter')) {
      if (isOpen(row) !== (e.key === 'ArrowRight') || e.key === 'Enter') toggleFold(row.key)
    }
  }

  onMount(() => {
    const ro = new ResizeObserver(() => setHeight(scroller.clientHeight))
    ro.observe(scroller)
    window.addEventListener('keydown', onKey)
    onCleanup(() => {
      ro.disconnect()
      window.removeEventListener('keydown', onKey)
    })
  })

  const Head = (p: { k: SortKey; label: string; class: string; total?: string }) => (
    <button class={`col ${p.class}`} classList={{ on: sort().key === p.k }} onClick={() => toggleSort(p.k)}>
      <Show when={p.total}>
        <b>{p.total}</b>
      </Show>
      <span>
        {p.label}
        <Show when={sort().key === p.k}>
          <I name="down" size={11} class={sort().dir === 1 ? 'flip' : ''} />
        </Show>
      </span>
    </button>
  )

  const s = () => sample()
  const memPct = () => (s() ? (s()!.mem_used / s()!.mem_total) * 100 : 0)
  const diskNow = () => (s()?.disk_read ?? 0) + (s()?.disk_write ?? 0)
  const totalOf: Record<Column, () => string | undefined> = {
    pid: () => undefined,
    cpu: () => fmtPct(s()?.cpu ?? 0),
    mem: () => fmtPct(memPct()),
    gpu: () => fmtPct(s()?.gpu?.usage ?? 0),
    disk: () => fmtRate(diskNow()),
    threads: () => undefined,
  }
  const columnsMenu = (e: MouseEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect()
    openMenu(
      new MouseEvent('click', { clientX: r.left, clientY: r.bottom + 4 }),
      COLUMNS.filter((c) => c.id !== 'gpu' || s()?.gpu).map((c) => ({
        label: `${settings.columns[c.id] ? 'Hide' : 'Show'} ${c.label}`,
        run: () => setSettings('columns', c.id, !settings.columns[c.id]),
      })),
    )
  }

  return (
    <>
      <section class="cards" style={{ '--n': s()?.gpu ? 5 : 4 }}>
        <button class="card" classList={{ on: showCores() }} style={{ '--c': 'var(--k-folder)' }} title="Show each core" onClick={() => setShowCores(!showCores())}>
          <span class="card-top">
            <span class="card-name">Processor</span>
            <b>{fmtPct(s()?.cpu ?? 0)}</b>
          </span>
          <Graph a={series().cpu} max={100} color="--k-folder" />
          <span class="card-sub">{machine()?.cpu || 'Reading'}</span>
        </button>
        <div class="card" style={{ '--c': 'var(--k-video)' }}>
          <span class="card-top">
            <span class="card-name">Memory</span>
            <b>{fmtPct(memPct())}</b>
          </span>
          <Graph a={series().mem} max={100} color="--k-video" />
          <span class="card-foot">
            <span class="card-sub">{s() ? `${fmtBytes(s()!.mem_used)} of ${fmtBytes(s()!.mem_total)}` : 'Reading'}</span>
            <button class="card-act" disabled={freeing()} title="Free what is ticked in the Cleaner (Ctrl+M)" onClick={() => freeMemory()}>
              {freeing() ? 'Freeing' : 'Free up'}
            </button>
          </span>
        </div>
        <Show when={s()?.gpu}>
          {(g) => (
            <div class="card" style={{ '--c': 'var(--k-image)' }}>
              <span class="card-top">
                <span class="card-name">Graphics</span>
                <b>{fmtPct(g().usage)}</b>
              </span>
              <Graph a={series().gpu} max={100} color="--k-image" />
              <span class="card-sub">
                {fmtBytes(g().mem_used)}
                <Show when={g().mem_total}> of {fmtBytes(g().mem_total)}</Show>
                <Show when={g().sensors}>, {g().sensors!.temp.toFixed(0)} °C</Show>
              </span>
            </div>
          )}
        </Show>
        <div class="card" style={{ '--c': 'var(--k-audio)' }}>
          <span class="card-top">
            <span class="card-name">Disk</span>
            <b>{fmtRate(diskNow())}</b>
          </span>
          <Graph a={series().read} b={series().write} color="--k-audio" />
          <span class="card-sub">
            Read {fmtRate(s()?.disk_read ?? 0)}, write {fmtRate(s()?.disk_write ?? 0)}
          </span>
        </div>
        <div class="card" style={{ '--c': 'var(--mark)' }}>
          <span class="card-top">
            <span class="card-name">Network</span>
            <b>{fmtRate((s()?.net_down ?? 0) + (s()?.net_up ?? 0))}</b>
          </span>
          <Graph a={series().down} b={series().up} color="--mark" />
          <span class="card-sub">
            Down {fmtRate(s()?.net_down ?? 0)}, up {fmtRate(s()?.net_up ?? 0)}
          </span>
        </div>
      </section>

      <Show when={showCores()}>
        <section class="cores">
          <Index each={series().cores}>
            {(core, i) => (
              <div class="core">
                <Graph a={core()} max={100} color="--k-folder" />
                <span>
                  Core {i} <b>{fmtPct(core()[core().length - 1] ?? 0)}</b>
                </span>
              </div>
            )}
          </Index>
        </section>
      </Show>

      <div class="ptable" style={{ '--cols': template() }}>
        <div class="ptable-main">
          <div class="cols">
            <div class="col c-name">
              <span class="view-tools">
                <button class="tool" classList={{ on: settings.view === 'tree' }} title={settings.view === 'tree' ? 'Group processes by name' : 'Nest processes under what started them'} onClick={() => setView(settings.view === 'tree' ? 'groups' : 'tree')}>
                  <I name="tree" size={15} />
                </button>
                <button class="tool" title="Choose columns" onClick={columnsMenu}>
                  <I name="columns" size={15} />
                </button>
                <button class="tool" classList={{ on: showDetails() }} title="Details of the selected process (Enter)" onClick={() => setShowDetails(!showDetails())}>
                  <I name="panel" size={15} />
                </button>
              </span>
              <button class="col-sort" classList={{ on: sort().key === 'name' }} onClick={() => toggleSort('name')}>
                Name
                <Show when={sort().key === 'name'}>
                  <I name="down" size={11} class={sort().dir === 1 ? 'flip' : ''} />
                </Show>
              </button>
            </div>
            <For each={shownColumns()}>{(c) => <Head k={c.id} label={c.label} class={c.id === 'mem' ? 'c-mem' : c.id === 'pid' ? 'c-pid' : 'c-num'} total={totalOf[c.id]()} />}</For>
          </div>

          <div class="scroller" ref={scroller} onScroll={() => setTop(scroller.scrollTop)} onPointerDown={(e) => e.target === e.currentTarget && setSelection(new Set<string>())}>
            <div class="spacer" style={{ height: `${rows().length * ROW + 8}px` }}>
              <div class="window" style={{ transform: `translateY(${range().first * ROW}px)` }}>
                <Index each={visible()}>
                  {(row) => (
                    <div
                      class="row"
                      classList={{ selected: selection().has(row().key), child: row().child, asleep: isSuspended(row().pids) }}
                      onPointerDown={(e) => select(e, row())}
                      onDblClick={() => (row().folds ? toggleFold(row().key) : setShowDetails(true))}
                      onContextMenu={(e) => openMenu(e, rowMenu(row()))}
                    >
                      <span class="c-name" style={{ 'padding-left': `${6 + row().depth * 18}px` }}>
                        <Show when={row().folds} fallback={<i class="twist" />}>
                          <button class="twist" classList={{ open: isOpen(row()) }} title={row().group ? 'Show each process' : 'Show what it started'} onPointerDown={(e) => e.stopPropagation()} onClick={() => toggleFold(row().key)}>
                            <I name="chevron" size={12} />
                          </button>
                        </Show>
                        <AppIcon path={row().exe} />
                        <span class="name">{appName(row().name)}</span>
                        <Show when={row().count > 1}>
                          <em>{row().count}</em>
                        </Show>
                        <Show when={isSuspended(row().pids)}>
                          <em class="tag">Suspended</em>
                        </Show>
                      </span>
                      <Show when={has('pid')}>
                        <span class="c-pid">{row().group ? '' : row().pid}</span>
                      </Show>
                      <Show when={has('cpu')}>
                        <span class="c-num heat" style={{ '--heat': Math.min(1, row().cpu / 50) }}>
                          {fmtPct(row().cpu)}
                        </span>
                      </Show>
                      <Show when={has('mem')}>
                        <span class="c-mem">
                          <span class="track">
                            <i style={{ transform: `scaleX(${row().mem / maxMem()})` }} />
                          </span>
                          <b>{fmtBytes(row().mem)}</b>
                        </span>
                      </Show>
                      <Show when={has('gpu')}>
                        <span class="c-num" classList={{ quiet: row().gpu < 0.05 }} title={row().gpuMem ? `${fmtBytes(row().gpuMem)} of graphics memory` : undefined}>
                          {fmtPct(row().gpu)}
                        </span>
                      </Show>
                      <Show when={has('disk')}>
                        <span class="c-num" classList={{ quiet: row().disk < 1024 }}>
                          {fmtRate(row().disk)}
                        </span>
                      </Show>
                      <Show when={has('threads')}>
                        <span class="c-num quiet">{row().threads}</span>
                      </Show>
                    </div>
                  )}
                </Index>
              </div>
            </div>
            <Show when={sample() && !rows().length}>
              <div class="empty">
                <h3>No process matches "{filter()}"</h3>
                <p>Try part of a name, or an exact PID.</p>
              </div>
            </Show>
          </div>
        </div>

        <Show when={showDetails()}>
          <Show
            when={current()}
            fallback={
              <aside class="drawer">
                <div class="empty">
                  <h3>{picked().length ? `${picked().length} selected` : 'Nothing selected'}</h3>
                  <p>Select one process to see its details.</p>
                </div>
              </aside>
            }
          >
            {(row) => <Drawer row={row()} close={() => setShowDetails(false)} end={() => askEnd(target(row()), false)} suspend={() => void suspend(target(row()), !isSuspended(row().pids))} suspended={isSuspended(row().pids)} search={() => void searchOnline(row())} />}
          </Show>
        </Show>
      </div>

      <footer class="status">
        <Show
          when={picked().length}
          fallback={
            <span class="count">
              {totals().processes} processes
              <Show when={machine()}>
                , {machine()!.cores} cores and {machine()!.threads} threads, up {fmtUptime(machine()!.boot)}
              </Show>
              <Show when={paused()}>, paused</Show>
            </span>
          }
        >
          <span class="count">
            <Show when={current()} fallback={<b>{target().name} selected</b>}>
              <b>{appName(current()!.name)}</b>
            </Show>
            {fmtPct(picked().reduce((n, r) => n + r.cpu, 0))} processor, {fmtBytes(picked().reduce((n, r) => n + r.mem, 0))} memory
          </span>
        </Show>
        <span class="grow" />
        <Show when={picked().length}>
          <button class="btn small" onClick={() => void suspend(target(), !isSuspended(target().pids))}>
            {isSuspended(target().pids) ? 'Resume' : 'Suspend'}
          </button>
          <button class="btn danger small" onClick={() => askEnd(target(), false)}>
            {target().count > 1 ? `End all ${target().count}` : 'End task'}
          </button>
        </Show>
      </footer>
    </>
  )
}

/** Everything about one process (or the first of a group), kept live while it is open. */
function Drawer(props: { row: Row; close: () => void; end: () => void; suspend: () => void; suspended: boolean; search: () => void }) {
  const [history, setHistory] = createSignal({ cpu: [] as number[], mem: [] as number[], gpu: [] as number[] })
  const [showLibraries, setShowLibraries] = createSignal(false)
  const [info, { refetch }] = createResource(
    () => props.row.pid,
    (pid) => invoke<Details | null>('details', { pid, deep: true }).catch(() => null),
  )
  const timer = setInterval(refetch, 3000)
  onCleanup(() => clearInterval(timer))

  // A different process starts with empty graphs.
  createEffect(on(() => props.row.key, () => setHistory({ cpu: [], mem: [], gpu: [] })))
  createEffect(
    on(sample, () => {
      const r = props.row
      const add = (a: number[], v: number) => [...a.slice(-89), v]
      setHistory((h) => ({ cpu: add(h.cpu, r.cpu), mem: add(h.mem, r.mem), gpu: add(h.gpu, r.gpu) }))
    }),
  )
  const d = () => info.latest

  return (
    <aside class="drawer">
      <header>
        <AppIcon path={props.row.exe} size={28} />
        <div>
          <h3>{appName(props.row.name)}</h3>
          <p>{props.row.count > 1 ? `${props.row.count} processes, details of PID ${props.row.pid}` : `PID ${props.row.pid}`}</p>
        </div>
        <button class="tool" title="Close (Esc)" onClick={props.close}>
          <I name="close" size={15} />
        </button>
      </header>
      <div class="drawer-body">
        <div class="drawer-graphs">
          <div style={{ '--c': 'var(--k-folder)' }}>
            <span>
              Processor <b>{fmtPct(props.row.cpu)}</b>
            </span>
            <Graph a={history().cpu} max={Math.max(10, ...history().cpu) * 1.2} color="--k-folder" />
          </div>
          <div style={{ '--c': 'var(--k-video)' }}>
            <span>
              Memory <b>{fmtBytes(props.row.mem)}</b>
            </span>
            <Graph a={history().mem} color="--k-video" />
          </div>
          <Show when={history().gpu.some((v) => v > 0.05)}>
            <div style={{ '--c': 'var(--k-image)' }}>
              <span>
                Graphics <b>{fmtPct(props.row.gpu)}</b>
              </span>
              <Graph a={history().gpu} max={100} color="--k-image" />
            </div>
          </Show>
        </div>

        <div class="drawer-acts">
          <button class="btn danger small" onClick={props.end}>
            {props.row.count > 1 ? `End all ${props.row.count}` : 'End task'}
          </button>
          <button class="btn small" onClick={props.suspend}>
            {props.suspended ? 'Resume' : 'Suspend'}
          </button>
          <button class="btn small" disabled={freeing()} onClick={() => freeMemory(props.row)}>
            Free memory
          </button>
          <button class="btn small" onClick={props.search}>
            Search online
          </button>
        </div>

        <Show when={d()} fallback={<p class="hint">{info.loading ? 'Reading' : 'Windows hides this process’s details.'}</p>}>
          <dl class="facts">
            <dt>Started</dt>
            <dd>{d()!.started ? since(d()!.started) : 'Unknown'}</dd>
            <dt>Started by</dt>
            <dd>{d()!.parent_name ? `${appName(d()!.parent_name)} (${d()!.parent})` : d()!.parent ? `PID ${d()!.parent}, no longer running` : 'Windows'}</dd>
            <dt>Priority</dt>
            <dd>{d()!.priority || 'Hidden'}</dd>
            <dt>Threads</dt>
            <dd>{props.row.threads}</dd>
            <dt>Handles</dt>
            <dd>{d()!.handles || 'Hidden'}</dd>
            <Show when={props.row.gpuMem}>
              <dt>Graphics memory</dt>
              <dd>{fmtBytes(props.row.gpuMem)}</dd>
            </Show>
            <Show when={d()!.exe}>
              <dt>File</dt>
              <dd class="path">
                <button class="link" title="Show file location" onClick={() => void invoke('reveal', { path: d()!.exe })}>
                  {d()!.exe}
                </button>
              </dd>
            </Show>
            <Show when={d()!.cwd}>
              <dt>Working folder</dt>
              <dd class="path">{d()!.cwd}</dd>
            </Show>
            <Show when={d()!.cmd}>
              <dt>Command line</dt>
              <dd class="path">
                <button class="link" title="Copy" onClick={() => void copy(d()!.cmd, 'Command line')}>
                  {d()!.cmd}
                </button>
              </dd>
            </Show>
          </dl>

          <h4>
            Connections <em>{d()!.connections.length}</em>
          </h4>
          <Show when={d()!.connections.length} fallback={<p class="hint">No open TCP connections.</p>}>
            <ul class="conns">
              <For each={d()!.connections.slice(0, 40)}>
                {(c) => (
                  <li>
                    <span>{c.remote || `Port ${c.local.split(':').pop()}`}</span>
                    <em>{c.state}</em>
                  </li>
                )}
              </For>
            </ul>
          </Show>

          <h4>
            <button class="link" onClick={() => setShowLibraries(!showLibraries())}>
              {showLibraries() ? 'Hide' : 'Show'} loaded libraries
            </button>
            <em>{d()!.modules.length || 'Hidden'}</em>
          </h4>
          <Show when={showLibraries()}>
            <ul class="conns libs">
              <For each={d()!.modules}>{(m) => <li title={m}>{m.split('\\').pop()}</li>}</For>
            </ul>
          </Show>
        </Show>
      </div>
    </aside>
  )
}
