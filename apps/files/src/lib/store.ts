import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { batch, createEffect, createSignal, on, type Accessor, type Setter } from 'solid-js'
import { reconcile } from 'solid-js/store'
import { cleanError, plural } from './format'
import { ipc, type Drive, type Hit, type Place, type TransferEvent } from './ipc'
import { createPane, type Pane } from './pane'
import { HOME, base, norm, parent, samePath } from './paths'
import { setSettings, settings, type Settings } from './settings'

// ---- Tabs -------------------------------------------------------------------

export interface Tab {
  id: string
  panes: Accessor<Pane[]>
  setPanes: Setter<Pane[]>
  active: Accessor<number>
  setActive: Setter<number>
}

let tabSeq = 0
function makeTab(paths: string[], activeIndex = 0): Tab {
  const [panes, setPanes] = createSignal(paths.slice(0, 2).map((p) => createPane(p)))
  const [active, setActive] = createSignal(Math.min(activeIndex, paths.length - 1))
  return { id: `t${++tabSeq}`, panes, setPanes, active, setActive }
}

export const [tabs, setTabs] = createSignal<Tab[]>([])
export const [activeTabId, setActiveTabId] = createSignal('')

export const activeTab = () => tabs().find((t) => t.id === activeTabId()) ?? tabs()[0]
export const activePane = (): Pane => {
  const tab = activeTab()
  return tab.panes()[tab.active()] ?? tab.panes()[0]
}
export const otherPane = (): Pane | undefined => {
  const tab = activeTab()
  return tab.panes().length > 1 ? tab.panes()[1 - tab.active()] : undefined
}
export const allPanes = () => tabs().flatMap((t) => t.panes())

export function newTab(path: string = HOME, select?: string) {
  const tab = makeTab([path])
  batch(() => {
    setTabs((list) => {
      const at = list.findIndex((t) => t.id === activeTabId())
      return [...list.slice(0, at + 1), tab, ...list.slice(at + 1)]
    })
    setActiveTabId(tab.id)
  })
  tab.panes()[0].navigate(path, { push: false, select })
}

export function closeTab(id: string) {
  const list = tabs()
  if (list.length === 1) {
    closeWindow()
    return
  }
  const at = list.findIndex((t) => t.id === id)
  if (at < 0) return
  batch(() => {
    if (activeTabId() === id) setActiveTabId(list[at === list.length - 1 ? at - 1 : at + 1].id)
    setTabs(list.filter((t) => t.id !== id))
  })
  list[at].panes().forEach((p) => p.dispose())
}

export function cycleTab(delta: number) {
  const list = tabs()
  const at = list.findIndex((t) => t.id === activeTabId())
  setActiveTabId(list[(at + delta + list.length) % list.length].id)
}

export function toggleSplit() {
  const tab = activeTab()
  const panes = tab.panes()
  if (panes.length > 1) {
    const keep = panes[tab.active()]
    panes.filter((p) => p !== keep).forEach((p) => p.dispose())
    batch(() => {
      tab.setPanes([keep])
      tab.setActive(0)
    })
  } else {
    const second = createPane(panes[0].path())
    second.setView(panes[0].view())
    batch(() => {
      tab.setPanes([panes[0], second])
      tab.setActive(1)
    })
    second.navigate(panes[0].path(), { push: false })
  }
}

export function focusPane(pane: Pane) {
  for (const tab of tabs()) {
    const i = tab.panes().indexOf(pane)
    if (i >= 0 && tab.active() !== i) tab.setActive(i)
  }
}

function closeWindow() {
  getCurrentWindow().close()
}

/** Open a path that may be a file, a folder, or gone. */
export async function openLocation(raw: string, o: { tab?: boolean; pane?: Pane } = {}) {
  const p = norm(raw)
  const kind = p === HOME ? 2 : await ipc.pathKind(p)
  if (kind === 0) {
    toast(`Can't find "${p}".`, 'error')
    return
  }
  const dir = kind === 2 ? p : parent(p)
  const select = kind === 1 ? p : undefined
  if (o.tab) newTab(dir, select)
  else (o.pane ?? activePane()).navigate(dir, { select })
}

// ---- Places and drives ------------------------------------------------------

export const [drives, setDrives] = createSignal<Drive[]>([])
export const [places, setPlaces] = createSignal<Place[]>([])

export const refreshDrives = () => ipc.drives().then(setDrives)

export function togglePin(path: string) {
  const has = settings.pins.some((p) => samePath(p, path))
  setSettings('pins', has ? settings.pins.filter((p) => !samePath(p, path)) : [...settings.pins, path])
}
export const isPinned = (path: string) => settings.pins.some((p) => samePath(p, path))

// ---- Toasts and running jobs --------------------------------------------------

export interface Toast {
  id: string
  kind: 'info' | 'error' | 'job'
  text: string
  detail?: string
  progress?: number
  cancel?: () => void
}

export const [toasts, setToasts] = createSignal<Toast[]>([])
let toastSeq = 0

export function dismissToast(id: string) {
  setToasts((list) => list.filter((t) => t.id !== id))
}

export function putToast(t: Toast, ttl = 0) {
  setToasts((list) => (list.some((x) => x.id === t.id) ? list.map((x) => (x.id === t.id ? t : x)) : [...list, t]))
  if (ttl) setTimeout(() => dismissToast(t.id), ttl)
}

export function toast(text: string, kind: 'info' | 'error' = 'info') {
  putToast({ id: `n${++toastSeq}`, kind, text }, kind === 'error' ? 7000 : 2600)
}

/** Show a busy toast while a promise runs; surfaces its error. */
export async function busy<T>(text: string, work: Promise<T>): Promise<T | undefined> {
  const id = `b${++toastSeq}`
  putToast({ id, kind: 'job', text })
  try {
    return await work
  } catch (e) {
    toast(cleanError(e), 'error')
    return undefined
  } finally {
    dismissToast(id)
  }
}

// ---- Overlays -----------------------------------------------------------------

export interface MenuItem {
  label?: string
  icon?: string
  keys?: string
  danger?: boolean
  run?: () => void
}
export const [menu, setMenu] = createSignal<{ x: number; y: number; items: MenuItem[] } | null>(null)
export const [paletteOpen, setPaletteOpen] = createSignal(false)

export interface DialogSpec {
  title: string
  body?: string
  input?: { value: string; placeholder?: string }
  buttons: { label: string; value: string; kind?: 'primary' | 'danger' }[]
}
export interface DialogResult {
  button: string
  text: string
}
export const [dialog, setDialog] = createSignal<(DialogSpec & { resolve: (r: DialogResult | null) => void }) | null>(null)

export function ask(spec: DialogSpec): Promise<DialogResult | null> {
  return new Promise((resolve) => {
    dialog()?.resolve(null)
    setDialog({
      ...spec,
      resolve: (r) => {
        setDialog(null)
        resolve(r)
      },
    })
  })
}

/** Paths marked by Cut: shown dimmed, moved on paste. */
export const [cutPaths, setCutPaths] = createSignal<Set<string>>(new Set())

// ---- Startup, persistence, events ----------------------------------------------

let restored = false

interface Saved {
  settings?: Partial<Settings>
  tabs?: { panes: string[]; active: number }[]
  activeTab?: number
}

function applyTheme() {
  const dark = settings.theme === 'system' ? !matchMedia('(prefers-color-scheme: light)').matches : settings.theme === 'dark'
  document.documentElement.dataset.theme = dark ? 'dark' : 'light'
}

export async function init() {
  let saved: Saved = {}
  try {
    saved = JSON.parse((await ipc.loadState()) ?? '{}')
  } catch {
    /* first run or unreadable state: start fresh */
  }
  if (saved.settings) setSettings(reconcile({ ...settings, ...saved.settings }))
  applyTheme()

  const reopened = (saved.tabs ?? []).filter((t) => t.panes?.length).map((t) => makeTab(t.panes, t.active))
  const list = reopened.length ? reopened : [makeTab([HOME])]
  restored = true
  batch(() => {
    setTabs(list)
    setActiveTabId(list[Math.min(saved.activeTab ?? 0, list.length - 1)].id)
  })
  for (const pane of allPanes()) pane.navigate(pane.path(), { push: false })

  ipc.initialPath().then((p) => {
    if (p) openLocation(p, { tab: true })
  })
  ipc.places().then(setPlaces)
  refreshDrives()
  window.addEventListener('focus', refreshDrives)
  matchMedia('(prefers-color-scheme: light)').addEventListener('change', applyTheme)

  listen<string>('open-path', (e) => openLocation(e.payload, { tab: true }))

  listen<{ id: string; path: string; size: number }>('folder-size', (e) => {
    const paneId = e.payload.id.split(':')[1]
    allPanes().find((p) => p.id === paneId)?.addSize(e.payload.id, e.payload.path, e.payload.size)
  })

  listen<{ id: string; hits: Hit[]; done: boolean }>('search-hits', (e) => {
    const paneId = e.payload.id.split(':')[1]
    allPanes().find((p) => p.id === paneId)?.addHits(e.payload.id, e.payload.hits, e.payload.done)
  })

  const reloadTimers = new Map<string, number>()
  listen<string[]>('fs-changed', (e) => {
    for (const pane of allPanes()) {
      if (!e.payload.some((dir) => samePath(dir, pane.path())) || reloadTimers.has(pane.id)) continue
      reloadTimers.set(
        pane.id,
        window.setTimeout(() => {
          reloadTimers.delete(pane.id)
          if (!pane.renaming()) pane.reload(true)
        }, 200),
      )
    }
  })

  listen<TransferEvent>('transfer', (e) => onTransfer(e.payload))
}

function onTransfer(t: TransferEvent) {
  const verb = t.mv ? 'Moving' : 'Copying'
  if (t.state === 'running') {
    putToast({
      id: t.id,
      kind: 'job',
      text: `${verb} to ${base(t.dest)}`,
      detail: t.filesTotal ? `${t.filesDone.toLocaleString()} of ${plural(t.filesTotal, 'file')} – ${t.current}` : 'Getting ready',
      progress: t.total ? t.done / t.total : undefined,
      cancel: () => ipc.cancelJob(t.id),
    })
    return
  }
  dismissToast(t.id)
  if (t.state === 'error') toast(t.error ?? 'The transfer failed.', 'error')
  else if (t.state === 'cancelled') toast(`${t.mv ? 'Move' : 'Copy'} cancelled.`)
  if (t.mv) setCutPaths(new Set<string>())
  refreshDrives()
  for (const pane of allPanes()) {
    if (pane.search()) continue
    const isDest = samePath(pane.path(), t.dest)
    pane.reload(true).then(() => {
      if (isDest && pane === activePane() && t.created.length === 1) pane.focusItem(`${t.dest.replace(/\\$/, '')}\\${t.created[0]}`)
    })
  }
}

/** Reactive wiring that needs an owner; call once from the root component. */
export function startEffects() {
  createEffect(() => {
    const dirs = [...new Set(allPanes().map((p) => p.path()).filter((p) => p !== HOME))]
    ipc.watchDirs(dirs)
  })

  createEffect(on(() => settings.theme, applyTheme))

  createEffect(
    on(
      () => settings.folderSizes,
      () => allPanes().forEach((p) => p.restartSizes()),
      { defer: true },
    ),
  )

  let saveTimer = 0
  createEffect(() => {
    const state: Saved = {
      settings: { ...settings, pins: [...settings.pins] },
      tabs: tabs().map((t) => ({ panes: t.panes().map((p) => p.path()), active: t.active() })),
      activeTab: tabs().findIndex((t) => t.id === activeTabId()),
    }
    const json = JSON.stringify(state)
    if (!restored) return // never overwrite saved state before it has been read
    clearTimeout(saveTimer)
    saveTimer = window.setTimeout(() => ipc.saveState(json), 400)
  })
}
