import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { createEffect, createRoot, createSignal } from 'solid-js'
import { createStore, reconcile } from 'solid-js/store'

export type Tab = 'processes' | 'performance' | 'cleaner' | 'automation' | 'startup' | 'services' | 'settings'
export const TABS: { id: Tab; label: string }[] = [
  { id: 'processes', label: 'Processes' },
  { id: 'performance', label: 'Performance' },
  { id: 'cleaner', label: 'Cleaner' },
  { id: 'automation', label: 'Automation' },
  { id: 'startup', label: 'Startup' },
  { id: 'services', label: 'Services' },
  { id: 'settings', label: 'Settings' },
]

/** Which kinds of memory a clean frees. All but `apps` need administrator rights. */
export interface PlanOptions {
  apps: boolean
  fileCache: boolean
  modified: boolean
  standbyLow: boolean
  standby: boolean
}

/** Fires once a reading has stayed over `over` for `secs` seconds. */
export interface Limit {
  on: boolean
  over: number
  secs: number
}

export type Column = 'pid' | 'cpu' | 'mem' | 'disk' | 'gpu' | 'threads'
export type Priority = 'high' | 'above' | 'normal' | 'below' | 'low'
export type CleanerPage = 'memory' | 'junk' | 'browsers' | 'space' | 'programs'
/** What to clean in one browser. */
export interface BrowserPick {
  cache: boolean
  cookies: boolean
  history: boolean
  downloads: boolean
}

export interface Settings {
  theme: 'dark' | 'light' | 'system'
  rate: number
  onTop: boolean
  /** The close button hides the window and leaves Monitor in the tray. */
  closeToTray: boolean
  /** Ask before ending a single process too. Groups and trees always ask. */
  confirmEnd: boolean
  /** Open on the tab that was showing last time, instead of Processes. */
  rememberTab: boolean
  lastTab: Tab
  /** Processes folded by name, or nested under what started them. */
  view: 'groups' | 'tree'
  columns: Record<Column, boolean>
  plan: PlanOptions
  /** Lower-case process names a clean never trims. */
  exclude: string[]
  auto: { enabled: boolean; threshold: number; cooldownMinutes: number }
  /** The part of the Cleaner that was open last. */
  cleanerPage: CleanerPage
  /** Which kinds of leftover files a disk clean deletes, by id. */
  junk: Record<string, boolean>
  /** Folders a disk clean never touches. */
  junkKeep: string[]
  /** Cleaning the ticked kinds without being asked: weekly, or when the system drive has under `freeGb` left. */
  junkSchedule: { mode: 'off' | 'weekly' | 'low'; freeGb: number }
  browsers: Record<string, BrowserPick>
  /** Sites whose cookies a browser clean keeps, so you stay signed in. */
  keepSites: string[]
  /** Lower-case process names always kept in efficiency mode. */
  efficient: string[]
  alerts: { cpu: Limit; mem: Limit; app: Limit; gpuTemp: Limit }
  /** Lower-case process name to the priority it always gets. */
  priorities: Record<string, Priority>
  game: {
    /** Lower-case process names frozen while game mode is on. */
    suspend: string[]
    /** Lower-case process names whose launch turns game mode on. */
    games: string[]
    auto: boolean
    clean: boolean
    /** Switch Windows to its High performance power plan meanwhile. */
    power: boolean
  }
}

const KEY = 'helm-monitor-settings'

const defaults = (): Settings => ({
  theme: 'dark',
  rate: 1000,
  onTop: false,
  closeToTray: false,
  confirmEnd: false,
  rememberTab: false,
  lastTab: 'processes',
  view: 'groups',
  columns: { pid: true, cpu: true, mem: true, disk: true, gpu: true, threads: false },
  plan: { apps: true, fileCache: false, modified: false, standbyLow: false, standby: false },
  exclude: [],
  auto: { enabled: false, threshold: 85, cooldownMinutes: 5 },
  cleanerPage: 'memory',
  junk: { temp: true },
  junkKeep: [],
  junkSchedule: { mode: 'off', freeGb: 20 },
  browsers: {},
  keepSites: [],
  efficient: [],
  alerts: {
    cpu: { on: false, over: 90, secs: 60 },
    mem: { on: false, over: 90, secs: 30 },
    app: { on: false, over: 50, secs: 60 },
    gpuTemp: { on: false, over: 85, secs: 20 },
  },
  priorities: {},
  game: { suspend: [], games: [], auto: false, clean: true, power: false },
})

function load(): Settings {
  const base = defaults()
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Settings>
    return {
      ...base,
      ...saved,
      columns: { ...base.columns, ...saved.columns },
      plan: { ...base.plan, ...saved.plan },
      auto: { ...base.auto, ...saved.auto },
      junk: { ...base.junk, ...saved.junk },
      junkSchedule: { ...base.junkSchedule, ...saved.junkSchedule },
      alerts: { ...base.alerts, ...saved.alerts },
      game: { ...base.game, ...saved.game },
    }
  } catch {
    return base
  }
}

export const [settings, setSettings] = createStore<Settings>(load())
export const [tab, setTabSignal] = createSignal<Tab>(settings.rememberTab ? settings.lastTab : 'processes')

export function setTab(next: Tab) {
  setTabSignal(next)
  setSettings('lastTab', next)
}

export const resetSettings = () => setSettings(reconcile(defaults()))

/** The plan the Cleaner, the automatic clean and game mode all run. */
export const cleanPlan = () => ({ ...settings.plan, exclude: [...settings.exclude] })

const systemLight = matchMedia('(prefers-color-scheme: light)')
const [systemIsLight, setSystemIsLight] = createSignal(systemLight.matches)
systemLight.addEventListener('change', (m) => setSystemIsLight(m.matches))

createRoot(() => {
  createEffect(() => localStorage.setItem(KEY, JSON.stringify(settings)))
  createEffect(() => {
    const light = settings.theme === 'light' || (settings.theme === 'system' && systemIsLight())
    document.documentElement.dataset.theme = light ? 'light' : 'dark'
  })
  // The mini monitor shares these settings but must not act on them a second time.
  if (location.hash === '#mini') return
  createEffect(() => void getCurrentWindow().setAlwaysOnTop(settings.onTop))
  createEffect(() => void invoke('set_interval', { ms: settings.rate }))
  createEffect(() => void invoke('set_close_to_tray', { on: settings.closeToTray }))
  createEffect(() => void invoke('set_auto_clean', { auto: { ...settings.auto, plan: cleanPlan() } }))
  createEffect(() =>
    invoke('set_junk_schedule', {
      schedule: { ...settings.junkSchedule, ids: Object.keys(settings.junk).filter((id) => settings.junk[id]), exclude: [...settings.junkKeep] },
    }),
  )
  createEffect(() =>
    invoke('set_automation', {
      config: {
        cpu: { ...settings.alerts.cpu },
        mem: { ...settings.alerts.mem },
        app: { ...settings.alerts.app },
        gpuTemp: { ...settings.alerts.gpuTemp },
        priorities: { ...settings.priorities },
        suspend: [...settings.game.suspend],
        games: [...settings.game.games],
        autoGame: settings.game.auto,
        cleanOnGame: settings.game.clean,
        powerOnGame: settings.game.power,
        efficient: [...settings.efficient],
        plan: cleanPlan(),
      },
    }),
  )
})
