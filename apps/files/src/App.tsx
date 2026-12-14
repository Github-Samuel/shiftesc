import { For, Show, createSignal, onCleanup, onMount } from 'solid-js'
import { commandFor, openSelection } from './lib/actions'
import { listenExternalDrops } from './lib/drag'
import { setSettings, settings } from './lib/settings'
import { activePane, activeTabId, dialog, init, menu, newTab, paletteOpen, setMenu, startEffects, tabs } from './lib/store'
import { ContextMenu, Dialog, DragGhost, Palette, Toasts } from './components/Overlays'
import { PaneView } from './components/PaneView'
import { Preview } from './components/Preview'
import { Sidebar } from './components/Sidebar'
import { TitleBar } from './components/TitleBar'

/** Keys the embedded browser would otherwise grab (reload, print, find). */
const browserKeys = new Set(['F5', 'F3', 'F7', 'Ctrl+R', 'Ctrl+P', 'Ctrl+F', 'Ctrl+G', 'Ctrl+J', 'Ctrl+U', 'Ctrl+Shift+R'])

let typed = ''
let typedAt = 0

function typeAhead(char: string) {
  const pane = activePane()
  const now = performance.now()
  typed = now - typedAt > 700 ? char : typed + char
  typedAt = now
  const rows = pane.rows()
  const start = rows.findIndex((it) => it.path === pane.cursor())
  const from = typed.length === 1 ? start + 1 : Math.max(0, start)
  for (let n = 0; n < rows.length; n++) {
    const i = (from + n) % rows.length
    if (rows[i].lower.startsWith(typed)) {
      pane.selectOnly(rows[i].path)
      pane.reveal(i)
      return
    }
  }
}

function onKey(e: KeyboardEvent) {
  if (dialog() || paletteOpen()) return
  if (menu()) {
    if (e.key === 'Escape') setMenu(null)
    return
  }
  const el = e.target as HTMLElement
  if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA') return

  const cmd = commandFor(e)
  if (cmd) {
    e.preventDefault()
    cmd.run()
    return
  }

  const pane = activePane()
  const grid = pane.view() === 'grid'
  const step = (delta: number) => {
    e.preventDefault()
    pane.moveCursor(delta, e.shiftKey)
  }
  switch (e.key) {
    case 'ArrowDown':
      return step(pane.cols)
    case 'ArrowUp':
      return step(-pane.cols)
    case 'ArrowRight':
      return grid ? step(1) : undefined
    case 'ArrowLeft':
      return grid ? step(-1) : undefined
    case 'PageDown':
      return step(pane.pageRows * pane.cols)
    case 'PageUp':
      return step(-pane.pageRows * pane.cols)
    case 'Home':
      return step(-1e9)
    case 'End':
      return step(1e9)
    case 'Enter': {
      e.preventDefault()
      const sel = pane.selected()
      if (e.ctrlKey && sel.length === 1 && sel[0].dir) newTab(sel[0].path)
      else openSelection()
      return
    }
    case 'Backspace':
      e.preventDefault()
      return pane.up()
    case 'Escape':
      if (pane.search()) pane.clearSearch()
      else if (pane.filter()) pane.setFilter('')
      else pane.clearSelection()
      return
    case ' ':
      e.preventDefault()
      setSettings('preview', !settings.preview)
      return
  }
  if (e.key.length === 1 && !e.ctrlKey && !e.altKey) {
    e.preventDefault()
    typeAhead(e.key.toLowerCase())
  }
}

export function App() {
  const [ready, setReady] = createSignal(false)

  onMount(async () => {
    await init()
    setReady(true)
    listenExternalDrops()

    const guard = (e: KeyboardEvent) => {
      const keys = `${e.ctrlKey ? 'Ctrl+' : ''}${e.shiftKey ? 'Shift+' : ''}${e.key.length === 1 ? e.key.toUpperCase() : e.key}`
      if (browserKeys.has(keys)) e.preventDefault()
    }
    const mouseNav = (e: MouseEvent) => {
      if (e.button === 3) activePane().back()
      else if (e.button === 4) activePane().forward()
    }
    const noMenu = (e: MouseEvent) => {
      if (!(e.target as HTMLElement).closest('input, textarea')) e.preventDefault()
    }
    window.addEventListener('keydown', guard, true)
    window.addEventListener('keydown', onKey)
    window.addEventListener('mouseup', mouseNav)
    window.addEventListener('contextmenu', noMenu)
    onCleanup(() => {
      window.removeEventListener('keydown', guard, true)
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('mouseup', mouseNav)
      window.removeEventListener('contextmenu', noMenu)
    })
  })

  startEffects()

  return (
    <Show when={ready()}>
      <div class="app">
        <TitleBar />
        <div class="body">
          <Show when={settings.sidebar}>
            <Sidebar />
          </Show>
          <main class="stage">
            <For each={tabs()}>
              {(tab) => (
                <div class="panes" classList={{ hidden: tab.id !== activeTabId(), split: tab.panes().length > 1 }}>
                  <For each={tab.panes()}>{(pane) => <PaneView pane={pane} split={tab.panes().length > 1} />}</For>
                </div>
              )}
            </For>
          </main>
          <Show when={settings.preview}>
            <Preview />
          </Show>
        </div>
        <ContextMenu />
        <Palette />
        <Dialog />
        <Toasts />
        <DragGhost />
      </div>
    </Show>
  )
}
