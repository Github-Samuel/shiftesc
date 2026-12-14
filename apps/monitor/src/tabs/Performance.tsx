import { invoke } from '@tauri-apps/api/core'
import { For, Index, Match, Show, Switch, createMemo, createResource, createSignal, onCleanup } from 'solid-js'
import { appName, apps, fmtBytes, fmtPct, fmtRate, fmtUptime, machine, sample, series, totals, type AppUse, type Machine } from '../state'
import { AppIcon, Choice, Graph, HistoryGraph, MemoryBar, freeMemory, freeing, type HistoryPoint } from '../ui'

type View = 'cpu' | 'mem' | 'gpu' | 'disk' | 'net'

/** How far back the big graph looks, in seconds. Zero is the live graph. */
const RANGES = [
  [0, 'Live'],
  [3600, '1 hour'],
  [6 * 3600, '6 hours'],
  [24 * 3600, '24 hours'],
] as const

const Stat = (p: { label: string; value: string }) => (
  <div class="stat">
    <dt>{p.label}</dt>
    <dd>{p.value}</dd>
  </div>
)

/** The apps using the most of one thing, with a bar each. */
function TopApps(p: { title: string; by: 'cpu' | 'mem' | 'disk' | 'gpu'; color: string; show: (a: AppUse) => string }) {
  const top = createMemo(() =>
    [...apps()]
      .sort((a, b) => b[p.by] - a[p.by])
      .slice(0, 6)
      .filter((a) => a[p.by] > 0),
  )
  const max = () => Math.max(1, top()[0]?.[p.by] ?? 1)
  return (
    <section class="top-apps" style={{ '--c': `var(${p.color})` }}>
      <h4>{p.title}</h4>
      <Show when={top().length} fallback={<p class="hint">Nothing is using any right now.</p>}>
        <Index each={top()}>
          {(app) => (
            <div class="top-app">
              <AppIcon path={app().exe} />
              <span class="name">{appName(app().name)}</span>
              <span class="track">
                <i style={{ transform: `scaleX(${app()[p.by] / max()})` }} />
              </span>
              <b>{p.show(app())}</b>
            </div>
          )}
        </Index>
      </Show>
    </section>
  )
}

interface Hog {
  name: string
  secs: number
  peak: number
}
interface Hogs {
  cpu: Hog[]
  mem: Hog[]
  disk: Hog[]
  covered: number
}

const span = (secs: number) => (secs < 90 ? `${secs} s` : secs < 5400 ? `${Math.round(secs / 60)} min` : `${(secs / 3600).toFixed(1)} h`)
const [hogs, { refetch: reloadHogs }] = createResource(() => invoke<Hogs>('hogs', { seconds: 24 * 3600 }))

/** Which apps were most often the heaviest over the last day, from the saved history. */
function Heaviest(p: { by: 'cpu' | 'mem' | 'disk'; what: string; color: string; show: (peak: number) => string }) {
  const list = () => hogs.latest?.[p.by] ?? []
  const most = () => Math.max(1, list()[0]?.secs ?? 1)
  const icon = (name: string) => apps().find((a) => a.id === name.toLowerCase())?.exe ?? ''
  return (
    <section class="top-apps" style={{ '--c': `var(${p.color})` }}>
      <h4>
        Most often the heaviest on {p.what} <span>over the last {span(hogs.latest?.covered ?? 0)} recorded</span>
      </h4>
      <Show when={list().length} fallback={<p class="hint">This fills in as ShiftEsc runs, also from the tray.</p>}>
        <For each={list()}>
          {(hog) => (
            <div class="top-app long">
              <AppIcon path={icon(hog.name)} />
              <span class="name">{appName(hog.name)}</span>
              <span class="track">
                <i style={{ transform: `scaleX(${hog.secs / most()})` }} />
              </span>
              <b>
                {span(hog.secs)}, peak {p.show(hog.peak)}
              </b>
            </div>
          )}
        </For>
      </Show>
    </section>
  )
}

export function Performance() {
  const hogTimer = setInterval(reloadHogs, 60_000)
  onCleanup(() => clearInterval(hogTimer))
  reloadHogs()
  const [view, setView] = createSignal<View>('cpu')
  const [eachCore, setEachCore] = createSignal(false)
  const [disks, { refetch }] = createResource(() => invoke<Machine['disks']>('disks'))
  const [range, setRange] = createSignal<number>(0)
  const [past, { refetch: reload }] = createResource(range, (seconds) => (seconds ? invoke<HistoryPoint[]>('history', { seconds }) : []))
  const timer = setInterval(() => {
    refetch()
    if (range()) reload()
  }, 10_000)
  onCleanup(() => clearInterval(timer))

  /** The live graph, or the saved one when a range is picked. Disk isn't saved, so it stays live. */
  const Big = (p: { live: () => any; value: (h: HistoryPoint) => number; max?: number; color: string; format: (v: number) => string }) => (
    <Show when={range() && view() !== 'disk'} fallback={p.live()}>
      <HistoryGraph points={past.latest ?? []} seconds={range()} value={p.value} max={p.max} color={p.color} format={p.format} />
    </Show>
  )
  const pct = (v: number) => `${v.toFixed(0)}%`

  const s = () => sample()
  const memPct = () => (s() ? (s()!.mem_used / s()!.mem_total) * 100 : 0)
  const peak = (a: number[]) => a.reduce((m, v) => Math.max(m, v), 0)

  const Pick = (p: { id: View; name: string; value: string; color: string; a: number[]; b?: number[]; max?: number }) => (
    <button class="card pick" classList={{ on: view() === p.id }} style={{ '--c': `var(${p.color})` }} onClick={() => setView(p.id)}>
      <span class="card-top">
        <span class="card-name">{p.name}</span>
        <b>{p.value}</b>
      </span>
      <Graph a={p.a} b={p.b} max={p.max} color={p.color} />
    </button>
  )

  return (
    <div class="perf">
      <nav class="perf-picks">
        <Pick id="cpu" name="Processor" value={fmtPct(s()?.cpu ?? 0)} color="--k-folder" a={series().cpu} max={100} />
        <Pick id="mem" name="Memory" value={fmtPct(memPct())} color="--k-video" a={series().mem} max={100} />
        <Show when={s()?.gpu}>
          <Pick id="gpu" name="Graphics" value={fmtPct(s()!.gpu!.usage)} color="--k-image" a={series().gpu} max={100} />
        </Show>
        <Pick id="disk" name="Disk" value={fmtRate((s()?.disk_read ?? 0) + (s()?.disk_write ?? 0))} color="--k-audio" a={series().read} b={series().write} />
        <Pick id="net" name="Network" value={fmtRate((s()?.net_down ?? 0) + (s()?.net_up ?? 0))} color="--mark" a={series().down} b={series().up} />
      </nav>

      <div class="perf-detail">
        <Show when={view() !== 'disk'}>
          <div class="range">
            <Choice label="How far back the graph goes" value={range()} options={RANGES} set={setRange} />
          </div>
        </Show>
        <Switch>
          <Match when={view() === 'cpu'}>
            <header class="perf-head" style={{ '--c': 'var(--k-folder)' }}>
              <div>
                <h2>Processor</h2>
                <p>{machine()?.cpu || 'Reading'}</p>
              </div>
              <button class="btn small" classList={{ on: eachCore() }} onClick={() => setEachCore(!eachCore())}>
                {eachCore() ? 'Show overall' : 'Show each core'}
              </button>
              <b>{fmtPct(s()?.cpu ?? 0)}</b>
            </header>
            <Show
              when={eachCore() && !range()}
              fallback={<Big live={() => <Graph class="big" a={series().cpu} max={100} color="--k-folder" scale={() => '100%'} />} value={(h) => h.cpu} max={100} color="--k-folder" format={pct} />}
            >
              <section class="cores tall">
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
            <dl class="stats">
              <Stat label="In use" value={fmtPct(s()?.cpu ?? 0)} />
              <Stat label="Highest in the graph" value={fmtPct(peak(series().cpu))} />
              <Stat label="Cores" value={String(machine()?.cores ?? '')} />
              <Stat label="Threads" value={String(machine()?.threads ?? '')} />
              <Stat label="Processes" value={String(totals().processes)} />
              <Stat label="Up for" value={machine() ? fmtUptime(machine()!.boot) : ''} />
            </dl>
            <TopApps title="Using the processor most" by="cpu" color="--k-folder" show={(a) => fmtPct(a.cpu)} />
            <Heaviest by="cpu" what="the processor" color="--k-folder" show={fmtPct} />
          </Match>

          <Match when={view() === 'mem'}>
            <header class="perf-head" style={{ '--c': 'var(--k-video)' }}>
              <div>
                <h2>Memory</h2>
                <p>{s() ? `${fmtBytes(s()!.mem_total)} installed` : 'Reading'}</p>
              </div>
              <button class="btn small" disabled={freeing()} onClick={() => freeMemory()}>
                {freeing() ? 'Freeing' : 'Free up'}
              </button>
              <b>{fmtPct(memPct())}</b>
            </header>
            <Big live={() => <Graph class="big" a={series().mem} max={100} color="--k-video" scale={() => '100%'} />} value={(h) => h.mem} max={100} color="--k-video" format={pct} />
            <MemoryBar />
            <dl class="stats">
              <Stat label="In use" value={fmtBytes(s()?.mem_used ?? 0)} />
              <Stat label="Available" value={fmtBytes(s()?.mem_available ?? 0)} />
              <Stat label="Installed" value={fmtBytes(s()?.mem_total ?? 0)} />
              <Stat label="Page file in use" value={fmtBytes(s()?.swap_used ?? 0)} />
              <Stat label="Page file size" value={fmtBytes(s()?.swap_total ?? 0)} />
              <Stat label="Highest in the graph" value={fmtPct(peak(series().mem))} />
            </dl>
            <TopApps title="Using the most memory" by="mem" color="--k-video" show={(a) => fmtBytes(a.mem)} />
            <Heaviest by="mem" what="memory" color="--k-video" show={fmtBytes} />
          </Match>

          <Match when={view() === 'gpu' && s()?.gpu}>
            <header class="perf-head" style={{ '--c': 'var(--k-image)' }}>
              <div>
                <h2>Graphics</h2>
                <p>{machine()?.gpu || 'Graphics card'}</p>
              </div>
              <b>{fmtPct(s()!.gpu!.usage)}</b>
            </header>
            <Big live={() => <Graph class="big" a={series().gpu} max={100} color="--k-image" scale={() => '100%'} />} value={(h) => h.gpu} max={100} color="--k-image" format={pct} />
            <dl class="stats">
              <Stat label="In use" value={fmtPct(s()!.gpu!.usage)} />
              <Stat label="Memory in use" value={fmtBytes(s()!.gpu!.mem_used)} />
              <Stat label="Memory on the card" value={s()!.gpu!.mem_total ? fmtBytes(s()!.gpu!.mem_total) : 'Unknown'} />
              <Stat label="Temperature" value={s()!.gpu!.sensors ? `${s()!.gpu!.sensors!.temp.toFixed(0)} °C` : 'Not reported'} />
              <Stat label="Fan" value={s()!.gpu!.sensors ? `${s()!.gpu!.sensors!.fan.toFixed(0)}%` : 'Not reported'} />
              <Stat label="Power draw" value={s()!.gpu!.sensors ? `${s()!.gpu!.sensors!.power.toFixed(0)} W` : 'Not reported'} />
            </dl>
            <TopApps title="Using the graphics card most" by="gpu" color="--k-image" show={(a) => fmtPct(a.gpu)} />
          </Match>

          <Match when={view() === 'disk'}>
            <header class="perf-head" style={{ '--c': 'var(--k-audio)' }}>
              <div>
                <h2>Disk</h2>
                <p>Reading and writing by every process, added together. Writing is dashed.</p>
              </div>
              <b>{fmtRate((s()?.disk_read ?? 0) + (s()?.disk_write ?? 0))}</b>
            </header>
            <Graph class="big" a={series().read} b={series().write} color="--k-audio" scale={fmtRate} />
            <dl class="stats two">
              <Stat label="Reading" value={fmtRate(s()?.disk_read ?? 0)} />
              <Stat label="Writing" value={fmtRate(s()?.disk_write ?? 0)} />
              <Stat label="Fastest read in the graph" value={fmtRate(peak(series().read))} />
              <Stat label="Fastest write in the graph" value={fmtRate(peak(series().write))} />
            </dl>
            <section class="top-apps">
              <h4>Drives</h4>
              <For each={disks() ?? []}>
                {(d) => {
                  const used = () => (d.total ? (d.total - d.free) / d.total : 0)
                  return (
                    <div class="drive">
                      <span class="name">
                        {d.mount.replace(/\\$/, '')} {d.name}
                      </span>
                      <span class="meter" classList={{ full: used() > 0.9 }}>
                        <i style={{ transform: `scaleX(${used()})` }} />
                      </span>
                      <b>
                        {fmtBytes(d.free)} free of {fmtBytes(d.total)}
                      </b>
                    </div>
                  )
                }}
              </For>
            </section>
            <TopApps title="Using the disk most" by="disk" color="--k-audio" show={(a) => fmtRate(a.disk)} />
            <Heaviest by="disk" what="the disk" color="--k-audio" show={fmtRate} />
          </Match>

          <Match when={view() === 'net'}>
            <header class="perf-head" style={{ '--c': 'var(--mark)' }}>
              <div>
                <h2>Network</h2>
                <p>Every adapter added together. Uploading is dashed.</p>
              </div>
              <b>{fmtRate((s()?.net_down ?? 0) + (s()?.net_up ?? 0))}</b>
            </header>
            <Big live={() => <Graph class="big" a={series().down} b={series().up} color="--mark" scale={fmtRate} />} value={(h) => h.down + h.up} color="--mark" format={fmtRate} />
            <dl class="stats two">
              <Stat label="Downloading" value={fmtRate(s()?.net_down ?? 0)} />
              <Stat label="Uploading" value={fmtRate(s()?.net_up ?? 0)} />
              <Stat label="Fastest download in the graph" value={fmtRate(peak(series().down))} />
              <Stat label="Fastest upload in the graph" value={fmtRate(peak(series().up))} />
            </dl>
          </Match>
        </Switch>
      </div>
    </div>
  )
}
