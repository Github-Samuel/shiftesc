import { invoke } from '@tauri-apps/api/core'
import { For, Show, createEffect, createSignal, onCleanup, onMount, type JSX } from 'solid-js'
import { cleanPlan, settings } from './settings'
import { HISTORY, appName, apps, elevated, fmtBytes, sample, type AppUse } from './state'

const glyphs: Record<string, string> = {
  search: 'M11 4a7 7 0 1 0 0 14a7 7 0 0 0 0-14zM20 20l-4-4',
  close: 'M6 6l12 12M18 6L6 18',
  min: 'M5 12h14',
  max: 'M6 6h12v12H6z',
  pause: 'M9 5v14M15 5v14',
  play: 'M8 5l11 7-11 7z',
  chevron: 'M9 6l6 6-6 6',
  down: 'M6 9l6 6 6-6',
  app: 'M4 5h16v14H4zM4 9h16',
  check: 'M5 12.5l4.5 4.5L19 7.5',
  refresh: 'M20 11a8 8 0 1 0-2.3 6.3M20 4v7h-7',
  warn: 'M12 8v5M12 16.5v.5M12 3l9.5 17h-19z',
  shield: 'M12 3l8 3v6c0 4.5-3.2 8-8 9c-4.8-1-8-4.5-8-9V6z',
  processes: 'M4 6h16M4 12h16M4 18h10',
  performance: 'M3 12h4l3-8l4 16l3-8h4',
  cleaner: 'M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8zM19 16v4M17 18h4',
  startup: 'M12 3v9M6.3 6.3a8 8 0 1 0 11.4 0',
  services: 'M12 3l9 5l-9 5l-9-5zM3 13l9 5l9-5',
  settings: 'M4 7h10M18 7h2M4 17h2M10 17h10M16 5v4M8 15v4',
  automation: 'M13 3L5 13.5h6L10 21l8-10.5h-6z',
  columns: 'M4 5h16v14H4zM9.5 5v14M14.5 5v14',
  tree: 'M6 4v13h5M6 10h5M14 8.5h5M14 17h5',
  panel: 'M4 5h16v14H4zM14.5 5v14',
  plus: 'M12 5v14M5 12h14',
  mini: 'M3 9h18v6H3zM7 12h4',
  folder: 'M3 6.5h6l2 2.5h10v10.5H3z',
  file: 'M6 3h8l4 4v14H6zM14 3v4h4',
  leaf: 'M5 19c0-8 5-13 14-14c-1 9-6 14-14 14zM5 19l7-7',
}

export const I = (p: { name: string; size?: number; class?: string }) => (
  <svg
    class={`icon ${p.class ?? ''}`}
    width={p.size ?? 16}
    height={p.size ?? 16}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.7"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path d={glyphs[p.name]} />
  </svg>
)

/** The program's own icon, or a plain window when it has no file to read one from. */
export function AppIcon(p: { path: string; size?: number }) {
  // Some paths have no icon Windows can draw, such as a file that was since removed.
  const [failed, setFailed] = createSignal('')
  return (
    <Show when={p.path && failed() !== p.path} fallback={<I name="app" size={p.size ?? 16} class="no-icon" />}>
      <img src={`http://thumb.localhost/?p=${encodeURIComponent(p.path)}&s=32`} width={p.size ?? 16} height={p.size ?? 16} draggable={false} onError={() => setFailed(p.path)} />
    </Show>
  )
}

const rgba = (hex: string, alpha: number) => {
  const m = /^#([0-9a-f]{6})$/i.exec(hex)
  if (!m) return hex
  const n = parseInt(m[1], 16)
  return `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`
}

/**
 * A filled line graph of recent readings. `b` draws a second, dashed line.
 * `scale` labels the top of the graph and how far back it goes.
 */
export function Graph(props: { a: number[]; b?: number[]; max?: number; color: string; class?: string; scale?: (top: number) => string }) {
  let canvas!: HTMLCanvasElement
  const [size, setSize] = createSignal({ w: 0, h: 0 })
  const [top, setTop] = createSignal(0)

  onMount(() => {
    const ro = new ResizeObserver(() => setSize({ w: canvas.clientWidth, h: canvas.clientHeight }))
    ro.observe(canvas)
    onCleanup(() => ro.disconnect())
  })

  createEffect(() => {
    const { w, h } = size()
    const a = props.a
    const b = props.b
    if (!w || !h) return
    const dpr = devicePixelRatio
    canvas.width = Math.round(w * dpr)
    canvas.height = Math.round(h * dpr)
    const ctx = canvas.getContext('2d')!
    ctx.scale(dpr, dpr)
    const css = getComputedStyle(canvas)
    const color = css.getPropertyValue(props.color).trim()
    const max = props.max ?? Math.max(1024, ...a, ...(b ?? [])) * 1.15
    setTop(max)
    // Room on the right for the dot that marks the newest reading.
    const right = w - 5
    const x = (i: number, n: number) => right - (n - 1 - i) * (right / (HISTORY - 1))
    const y = (v: number) => h - 1.5 - (Math.min(v, max) / max) * (h - 6)

    ctx.strokeStyle = css.getPropertyValue('--grid').trim()
    ctx.lineWidth = 1
    for (const f of [0.25, 0.5, 0.75]) {
      ctx.beginPath()
      ctx.moveTo(0, Math.round(h * f) + 0.5)
      ctx.lineTo(w, Math.round(h * f) + 0.5)
      ctx.stroke()
    }
    // Curves through the midpoints, so the line has no corners.
    const trace = (pts: number[]) => {
      const n = pts.length
      ctx.beginPath()
      ctx.moveTo(x(0, n), y(pts[0]))
      for (let i = 1; i < n - 1; i++) {
        ctx.quadraticCurveTo(x(i, n), y(pts[i]), (x(i, n) + x(i + 1, n)) / 2, (y(pts[i]) + y(pts[i + 1])) / 2)
      }
      ctx.lineTo(x(n - 1, n), y(pts[n - 1]))
    }
    if (a.length > 1) {
      trace(a)
      ctx.lineTo(right, h)
      ctx.lineTo(x(0, a.length), h)
      ctx.closePath()
      const fill = ctx.createLinearGradient(0, 0, 0, h)
      fill.addColorStop(0, rgba(color, 0.3))
      fill.addColorStop(1, rgba(color, 0.02))
      ctx.fillStyle = fill
      ctx.fill()
      trace(a)
      ctx.strokeStyle = color
      ctx.lineWidth = 1.75
      ctx.lineJoin = 'round'
      ctx.stroke()
    }
    if (b && b.length > 1) {
      trace(b)
      ctx.setLineDash([3, 3])
      ctx.strokeStyle = color
      ctx.lineWidth = 1.2
      ctx.stroke()
      ctx.setLineDash([])
    }
    if (a.length) {
      const end = y(a[a.length - 1])
      ctx.fillStyle = rgba(color, 0.22)
      ctx.beginPath()
      ctx.arc(right, end, 4.5, 0, Math.PI * 2)
      ctx.fill()
      ctx.fillStyle = color
      ctx.beginPath()
      ctx.arc(right, end, 2.2, 0, Math.PI * 2)
      ctx.fill()
    }
  })

  return (
    <div class={`graph ${props.class ?? ''}`}>
      <canvas ref={canvas} />
      <Show when={props.scale}>
        <span class="graph-top">{props.scale!(top())}</span>
        <span class="graph-span">Last {Math.round((HISTORY * settings.rate) / 1000)} seconds</span>
      </Show>
    </div>
  )
}

export interface HistoryPoint {
  t: number
  cpu: number
  mem: number
  gpu: number
  down: number
  up: number
  top: string
  top_cpu: number
}

const clock = (t: number) => new Date(t * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })

/** A graph of saved readings over `seconds`. Pointing at it shows that moment's value and busiest app. */
export function HistoryGraph(props: { points: HistoryPoint[]; seconds: number; value: (p: HistoryPoint) => number; max?: number; color: string; format: (v: number) => string }) {
  let canvas!: HTMLCanvasElement
  const [size, setSize] = createSignal({ w: 0, h: 0 })
  const [at, setAt] = createSignal<{ x: number; y: number; point: HistoryPoint } | null>(null)

  onMount(() => {
    const ro = new ResizeObserver(() => setSize({ w: canvas.clientWidth, h: canvas.clientHeight }))
    ro.observe(canvas)
    onCleanup(() => ro.disconnect())
  })

  const scale = () => {
    const pts = props.points
    const end = pts[pts.length - 1]?.t ?? 0
    const max = props.max ?? Math.max(1024, ...pts.map(props.value)) * 1.15
    const { w, h } = size()
    return {
      max,
      x: (t: number) => w - ((end - t) / props.seconds) * w,
      y: (v: number) => h - 1.5 - (Math.min(v, max) / max) * (h - 6),
    }
  }

  createEffect(() => {
    const { w, h } = size()
    const pts = props.points
    if (!w || !h) return
    const dpr = devicePixelRatio
    canvas.width = Math.round(w * dpr)
    canvas.height = Math.round(h * dpr)
    const ctx = canvas.getContext('2d')!
    ctx.scale(dpr, dpr)
    const css = getComputedStyle(canvas)
    const color = css.getPropertyValue(props.color).trim()
    const { x, y } = scale()
    ctx.strokeStyle = css.getPropertyValue('--grid').trim()
    for (const f of [0.25, 0.5, 0.75]) {
      ctx.beginPath()
      ctx.moveTo(0, Math.round(h * f) + 0.5)
      ctx.lineTo(w, Math.round(h * f) + 0.5)
      ctx.stroke()
    }
    if (pts.length < 2) return
    // A long gap means ShiftEsc wasn't running, so the line breaks there instead of bridging it.
    const gap = Math.max(60, (props.seconds / 480) * 4)
    const runs: HistoryPoint[][] = [[]]
    pts.forEach((p, i) => {
      if (i && p.t - pts[i - 1].t > gap) runs.push([])
      runs[runs.length - 1].push(p)
    })
    const fill = ctx.createLinearGradient(0, 0, 0, h)
    fill.addColorStop(0, rgba(color, 0.28))
    fill.addColorStop(1, rgba(color, 0.02))
    for (const run of runs) {
      if (run.length < 2) continue
      ctx.beginPath()
      run.forEach((p, i) => (i ? ctx.lineTo(x(p.t), y(props.value(p))) : ctx.moveTo(x(p.t), y(props.value(p)))))
      ctx.strokeStyle = color
      ctx.lineWidth = 1.5
      ctx.lineJoin = 'round'
      ctx.stroke()
      ctx.lineTo(x(run[run.length - 1].t), h)
      ctx.lineTo(x(run[0].t), h)
      ctx.closePath()
      ctx.fillStyle = fill
      ctx.fill()
    }
  })

  function point(e: MouseEvent) {
    const pts = props.points
    if (!pts.length) return setAt(null)
    const { x, y } = scale()
    const mx = e.offsetX
    const nearest = pts.reduce((best, p) => (Math.abs(x(p.t) - mx) < Math.abs(x(best.t) - mx) ? p : best))
    setAt({ x: x(nearest.t), y: y(props.value(nearest)), point: nearest })
  }

  return (
    <div class="graph big history" onMouseMove={point} onMouseLeave={() => setAt(null)}>
      <canvas ref={canvas} />
      <span class="graph-top">{props.format(scale().max)}</span>
      <span class="graph-span">
        <Show when={props.points.length} fallback="Nothing saved for this stretch yet. Readings are kept while ShiftEsc runs.">
          {clock(props.points[0].t)} to {clock(props.points[props.points.length - 1].t)}
        </Show>
      </span>
      <Show when={at()}>
        {(a) => (
          <>
            <i class="history-line" style={{ left: `${a().x}px` }} />
            <i class="history-dot" style={{ left: `${a().x}px`, top: `${a().y}px`, background: `var(${props.color})` }} />
            <div class="history-tip" classList={{ left: a().x > size().w - 200 }} style={{ left: `${a().x}px` }}>
              <b>{props.format(props.value(a().point))}</b> at {clock(a().point.t)}
              <Show when={a().point.top}>
                <span>
                  Busiest: {appName(a().point.top)}, {a().point.top_cpu.toFixed(0)}% processor
                </span>
              </Show>
            </div>
          </>
        )}
      </Show>
    </div>
  )
}

/** A button that lists the running apps, to add one to a list. `taken` are already in it. */
export function AppPicker(props: { label: string; taken: string[]; add: (id: string) => void }) {
  const [open, setOpen] = createSignal(false)
  const [query, setQuery] = createSignal('')
  let box!: HTMLDivElement
  const found = () => {
    const q = query().trim().toLowerCase()
    return apps()
      .filter((a) => !props.taken.includes(a.id) && (!q || a.id.includes(q)))
      .sort((a, b) => b.mem - a.mem)
      .slice(0, 40)
  }
  const outside = (e: Event) => {
    if (open() && e.target instanceof Node && !box.contains(e.target)) setOpen(false)
  }
  onMount(() => {
    window.addEventListener('pointerdown', outside, true)
    onCleanup(() => window.removeEventListener('pointerdown', outside, true))
  })
  const typed = () => {
    const q = query().trim().toLowerCase()
    return q && !found().some((a) => a.id === q) ? (q.endsWith('.exe') ? q : `${q}.exe`) : ''
  }
  const pick = (id: string) => {
    props.add(id)
    setQuery('')
    setOpen(false)
  }
  return (
    <div class="picker" ref={box}>
      <button class="btn small" onClick={() => setOpen(!open())}>
        <I name="plus" size={13} /> {props.label}
      </button>
      <Show when={open()}>
        <div class="picker-pop">
          <input
            ref={(el) => queueMicrotask(() => el.focus())}
            value={query()}
            placeholder="Running app, or type a name"
            spellcheck={false}
            onInput={(e) => setQuery(e.currentTarget.value)}
            onKeyDown={(e) => e.key === 'Escape' && setOpen(false)}
          />
          <div class="picker-list">
            <For each={found()}>
              {(app) => (
                <button onClick={() => pick(app.id)}>
                  <AppIcon path={app.exe} />
                  <span>{appName(app.name)}</span>
                </button>
              )}
            </For>
            <Show when={typed()}>
              <button onClick={() => pick(typed())}>
                <I name="plus" size={14} />
                <span>Add "{typed()}" though it isn't running</span>
              </button>
            </Show>
          </div>
        </div>
      </Show>
    </div>
  )
}

/** Memory split into what is in use, what Windows is only caching, and what is empty. */
export function MemoryBar() {
  const parts = () => {
    const s = sample()
    if (!s) return null
    return { used: s.mem_used, cached: s.mem_cached, free: s.mem_free, total: s.mem_total }
  }
  const pct = (n: number) => `${((n / (parts()?.total || 1)) * 100).toFixed(2)}%`
  return (
    <div class="membar">
      <div class="membar-track">
        <i class="used" style={{ width: pct(parts()?.used ?? 0) }} />
        <i class="cached" style={{ width: pct(parts()?.cached ?? 0) }} />
      </div>
      <ul class="legend">
        <li class="used">
          In use <b>{fmtBytes(parts()?.used ?? 0)}</b>
        </li>
        <li class="cached" title="Standby memory: Windows hands it over the moment an app asks">
          Cached <b>{fmtBytes(parts()?.cached ?? 0)}</b>
        </li>
        <li class="free">
          Free <b>{fmtBytes(parts()?.free ?? 0)}</b>
        </li>
      </ul>
    </div>
  )
}

export const Switch = (p: { on: boolean; set: (on: boolean) => void; label: string; disabled?: boolean }) => (
  <button class="switch" classList={{ on: p.on }} role="switch" aria-checked={p.on} aria-label={p.label} disabled={p.disabled} onClick={() => p.set(!p.on)}>
    <i />
  </button>
)

export const Check = (p: { on: boolean; set: (on: boolean) => void; label: string }) => (
  <button class="check" classList={{ on: p.on }} role="checkbox" aria-checked={p.on} aria-label={p.label} onClick={() => p.set(!p.on)}>
    <I name="check" size={12} />
  </button>
)

/** One choice out of a few, shown side by side. */
export function Choice<T extends string | number>(p: { value: T; options: readonly (readonly [T, string])[]; set: (v: T) => void; label: string }) {
  return (
    <div class="seg" role="group" aria-label={p.label}>
      <For each={p.options}>
        {([value, label]) => (
          <button class="rate" classList={{ on: p.value === value }} onClick={() => p.set(value)}>
            {label}
          </button>
        )}
      </For>
    </div>
  )
}

/** Shown wherever something needs administrator rights this copy doesn't have. */
export const AdminBanner = (p: { children: JSX.Element }) => (
  <Show when={!elevated()}>
    <div class="banner">
      <I name="shield" size={16} />
      <span>{p.children}</span>
      <button class="btn small" onClick={restartAsAdmin}>
        Restart as administrator
      </button>
    </div>
  </Show>
)

export const restartAsAdmin = () => invoke('relaunch_elevated').catch((e) => say(String(e), true))

// ---- Toasts, menus and confirmations, one of each for the whole window ---------------

export const [notice, setNotice] = createSignal<{ text: string; error: boolean } | null>(null)
let noticeTimer = 0

export function say(text: string, error = false) {
  setNotice({ text, error })
  clearTimeout(noticeTimer)
  noticeTimer = window.setTimeout(() => setNotice(null), error ? 6000 : 3000)
}

export interface MenuEntry {
  label?: string
  danger?: boolean
  run?: () => void
}

export const [menu, setMenu] = createSignal<{ x: number; y: number; items: MenuEntry[] } | null>(null)
export const openMenu = (e: MouseEvent, items: MenuEntry[]) => {
  e.preventDefault()
  setMenu({ x: e.clientX, y: e.clientY, items })
}

export interface Confirm {
  title: string
  body: string
  action: string
  danger?: boolean
  run: () => void
}

export const [confirm, setConfirm] = createSignal<Confirm | null>(null)

export const copy = (text: string, what: string) => navigator.clipboard.writeText(text).then(() => say(`${what} copied.`))

// ---- Freeing memory -----------------------------------------------------------------

export interface Cleaned {
  freed: number
  trimmed: number
  steps: { id: string; ok: boolean; note: string }[]
}

export const [freeing, setFreeing] = createSignal(false)
export const [lastClean, setLastClean] = createSignal<{ at: number; result: Cleaned; auto: boolean } | null>(null)

const MB = 1024 * 1024

/** Runs the plan chosen in the Cleaner, or trims just one app when given. */
export async function freeMemory(only?: AppUse | { name: string; pids: number[] }) {
  if (freeing()) return
  setFreeing(true)
  try {
    const plan = only ? { apps: true, pids: only.pids } : cleanPlan()
    const r = await invoke<Cleaned>('free_memory', { plan })
    if (only) {
      if (!r.trimmed) say(`Windows doesn't allow trimming ${only.name}.`, true)
      else say(r.freed < MB ? `${only.name} had nothing spare to give back.` : `Freed ${fmtBytes(r.freed)} from ${only.name}.`)
      return
    }
    setLastClean({ at: Date.now(), result: r, auto: false })
    const failed = r.steps.filter((s) => !s.ok && s.id !== 'apps')
    if (!r.steps.length) say('Nothing is ticked in the Cleaner, so nothing was freed.', true)
    else if (failed.length === r.steps.length) say('Nothing was freed. Everything ticked needs administrator rights.', true)
    else if (failed.length) say(`Freed ${fmtBytes(r.freed)}. ${failed.length} of ${r.steps.length} steps need administrator rights.`)
    else say(r.freed < MB ? 'Nothing spare to free right now.' : `Freed ${fmtBytes(r.freed)}.`)
  } catch (e) {
    say(`Couldn't free memory: ${e}`, true)
  } finally {
    setFreeing(false)
  }
}
