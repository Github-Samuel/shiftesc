import { For, Index, Show, createMemo, createSignal, onCleanup, onMount } from 'solid-js'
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
  setExpanded,
  setPaused,
  setSelection,
  sort,
  toggleSort,
  totals,
  type Row,
  type SortKey,
} from '../state'
import { AppIcon, I, confirm, menu, openMenu } from '../ui'
import { Cards } from './processes/Cards'
import { Drawer } from './processes/Drawer'
import { askEnd, isSuspended, rowMenu, searchOnline, suspend, targetOf } from './processes/actions'
import { COLUMNS, ROW, type Target } from './processes/model'

export function Processes() {
  const [showDetails, setShowDetails] = createSignal(false)
  const [top, setTop] = createSignal(0)
  const [height, setHeight] = createSignal(500)
  // The uptime in the footer is worked out from the clock, so something has to tick for it to move.
  const [now, setNow] = createSignal(Date.now())
  const clock = setInterval(() => setNow(Date.now()), 30_000)
  onCleanup(() => clearInterval(clock))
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
  const shownColumns = createMemo(() => COLUMNS.filter((c) => settings.columns[c.id] && (c.id !== 'gpu' || sample()?.gpu) && (!showDetails() || ['pid', 'cpu', 'mem'].includes(c.id))))
  const template = () => ['minmax(170px, 1fr)', ...shownColumns().map((c) => c.width)].join(' ')
  const has = (id: Column) => shownColumns().some((c) => c.id === id)

  const target = (row?: Row): Target => targetOf(picked(), row)
  const openDetails = (row: Row) => {
    setSelection(new Set([row.key]))
    setShowDetails(true)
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
    else if (e.key === 'Escape') showDetails() ? setShowDetails(false) : setSelection(new Set<string>())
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
      <Cards />

      <div class="ptable" style={{ '--cols': template() }}>
        <div class="ptable-main">
          <div class="cols">
            <div class="col c-name">
              <span class="view-tools">
                <button
                  class="tool"
                  classList={{ on: settings.view === 'tree' }}
                  title={settings.view === 'tree' ? 'Group processes by name' : 'Nest processes under what started them'}
                  onClick={() => setView(settings.view === 'tree' ? 'groups' : 'tree')}
                >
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
                      onContextMenu={(e) =>
                        openMenu(
                          e,
                          rowMenu(row(), target(row()), () => openDetails(row())),
                        )
                      }
                    >
                      <span class="c-name" style={{ 'padding-left': `${6 + row().depth * 18}px` }}>
                        <Show when={row().folds} fallback={<i class="twist" />}>
                          <button
                            class="twist"
                            classList={{ open: isOpen(row()) }}
                            title={row().group ? 'Show each process' : 'Show what it started'}
                            onPointerDown={(e) => e.stopPropagation()}
                            onClick={() => toggleFold(row().key)}
                          >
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
            {(row) => (
              <Drawer
                row={row()}
                close={() => setShowDetails(false)}
                end={() => askEnd(target(row()), false)}
                suspend={() => void suspend(target(row()), !isSuspended(row().pids))}
                suspended={isSuspended(row().pids)}
                search={() => void searchOnline(row())}
              />
            )}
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
                , {machine()!.cores} cores and {machine()!.threads} threads, up {fmtUptime(machine()!.boot, now())}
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
