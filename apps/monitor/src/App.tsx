import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { For, Match, Show, Switch, createEffect, onCleanup, onMount } from 'solid-js'
import { TABS, setSettings, setTab, settings, tab } from './settings'
import { elevated, filter, fmtBytes, fmtPct, game, paused, sample, setFilter, setGame, setPaused, start, type GameState } from './state'
import { Automation, setGameMode } from './tabs/Automation'
import { Cleaner } from './tabs/Cleaner'
import { Performance } from './tabs/Performance'
import { Processes } from './tabs/Processes'
import { Services } from './tabs/Services'
import { Settings } from './tabs/Settings'
import { Startup } from './tabs/Startup'
import { Choice, I, confirm, freeMemory, menu, notice, say, setConfirm, setLastClean, setMenu, type Cleaned } from './ui'

const win = getCurrentWindow()

const Vital = (p: { name: string; pct: number; color: string }) => (
  <span class="vital" style={{ '--c': `var(${p.color})` }}>
    <span>{p.name}</span>
    <b>{fmtPct(p.pct)}</b>
    <span class="track">
      <i style={{ transform: `scaleX(${Math.min(1, p.pct / 100)})` }} />
    </span>
  </span>
)

const filterHints: Partial<Record<string, string>> = {
  processes: 'Filter by name or PID',
  startup: 'Filter startup apps',
  services: 'Filter services',
}

export function App() {
  let menuBox: HTMLDivElement | undefined
  let filterInput: HTMLInputElement | undefined

  // A filter typed for one list means nothing in the next.
  createEffect(() => {
    tab()
    setFilter('')
  })

  // Keeps the menu on screen once its size is known.
  createEffect(() => {
    const m = menu()
    if (!m) return
    queueMicrotask(() => {
      if (!menuBox) return
      const r = menuBox.getBoundingClientRect()
      menuBox.style.left = `${Math.max(6, Math.min(m.x, innerWidth - r.width - 6))}px`
      menuBox.style.top = `${Math.max(6, Math.min(m.y, innerHeight - r.height - 6))}px`
    })
  })

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape' && (confirm() || menu())) {
      setConfirm(null)
      setMenu(null)
      return
    }
    // Stops the webview's own reload, print and find shortcuts.
    if (['F5', 'F3', 'F7'].includes(e.key) || (e.ctrlKey && ['r', 'p', 'g', 'j', 'u'].includes(e.key.toLowerCase()))) e.preventDefault()
    if (!e.ctrlKey || confirm()) return
    const key = e.key.toLowerCase()
    if (key === 'f') {
      e.preventDefault()
      filterInput?.focus()
      filterInput?.select()
    } else if (key === 'm') {
      e.preventDefault()
      freeMemory()
    } else if (key >= '1' && key <= String(TABS.length)) {
      e.preventDefault()
      setTab(TABS[Number(key) - 1].id)
    }
  }

  onMount(() => {
    start()
    const unlisten = Promise.all([
      listen<Cleaned>('autoclean', (e) => {
        setLastClean({ at: Date.now(), result: e.payload, auto: true })
        say(`Memory ran high, so ${fmtBytes(e.payload.freed)} was freed automatically.`)
      }),
      listen<string>('alert', (e) => say(e.payload, true)),
      listen<GameState>('game-mode', (e) => setGame(e.payload)),
      // Freed from the tray menu.
      listen<Cleaned>('cleaned', (e) => {
        setLastClean({ at: Date.now(), result: e.payload, auto: false })
        say(`Freed ${fmtBytes(e.payload.freed)} of memory.`)
      }),
      listen<number>('junk-cleaned', (e) => say(`The scheduled clean deleted ${fmtBytes(e.payload)} of leftover files.`)),
    ])
    const closeMenu = (e: Event) => {
      if (menu() && !(e.target instanceof Node && menuBox?.contains(e.target))) setMenu(null)
    }
    const noMenu = (e: MouseEvent) => e.preventDefault()
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('pointerdown', closeMenu, true)
    window.addEventListener('blur', closeMenu)
    window.addEventListener('contextmenu', noMenu)
    onCleanup(() => {
      unlisten.then((all) => all.forEach((off) => off()))
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('pointerdown', closeMenu, true)
      window.removeEventListener('blur', closeMenu)
      window.removeEventListener('contextmenu', noMenu)
    })
  })

  const live = () => tab() === 'processes' || tab() === 'performance'

  return (
    <div class="app">
      <aside class="side">
        <div class="brand" data-tauri-drag-region>
          <svg width="20" height="20" viewBox="0 0 20 20" aria-hidden="true">
            <rect x="1.5" y="10.5" width="3.4" height="7" rx="1.2" fill="var(--k-folder)" />
            <rect x="6.2" y="6.5" width="3.4" height="11" rx="1.2" fill="var(--k-folder)" />
            <rect x="10.9" y="2.5" width="3.4" height="15" rx="1.2" fill="var(--mark)" />
            <rect x="15.6" y="8.5" width="3.4" height="9" rx="1.2" fill="var(--k-folder)" />
          </svg>
          Taskman
        </div>
        <nav class="rail" aria-label="Sections">
          <For each={TABS}>
            {(t, i) => (
              <Show when={t.id !== 'settings'}>
                <button classList={{ on: tab() === t.id }} title={`${t.label} (Ctrl+${i() + 1})`} onClick={() => setTab(t.id)}>
                  <I name={t.id} size={17} />
                  <span>{t.label}</span>
                </button>
              </Show>
            )}
          </For>
        </nav>
        <button class="vitals" title="Open Performance" onClick={() => setTab('performance')}>
          <Vital name="Processor" pct={sample()?.cpu ?? 0} color="--k-folder" />
          <Vital name="Memory" pct={sample() ? (sample()!.mem_used / sample()!.mem_total) * 100 : 0} color="--k-video" />
          <Show when={sample()?.gpu}>
            <Vital name="Graphics" pct={sample()!.gpu!.usage} color="--k-image" />
          </Show>
        </button>
        <nav class="rail">
          <button classList={{ on: tab() === 'settings' }} title={`Settings (Ctrl+${TABS.length})`} onClick={() => setTab('settings')}>
            <I name="settings" size={17} />
            <span>Settings</span>
          </button>
        </nav>
      </aside>

      <div class="main">
        <header class="titlebar" data-tauri-drag-region>
          <Show when={filterHints[tab()]}>
            <label class="filter">
              <I name="search" size={14} />
              <input
                ref={filterInput}
                value={filter()}
                spellcheck={false}
                placeholder={filterHints[tab()]}
                onInput={(e) => setFilter(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') {
                    setFilter('')
                    e.currentTarget.blur()
                  }
                }}
              />
              <Show when={filter()} fallback={<kbd>Ctrl F</kbd>}>
                <button class="clear" title="Clear (Esc)" onClick={() => setFilter('')}>
                  <I name="close" size={12} />
                </button>
              </Show>
            </label>
          </Show>
          <Show when={elevated()}>
            <em class="tag ok" title="Running as administrator">
              Administrator
            </em>
          </Show>
          <Show when={game().active}>
            <button class="tag live" title="End game mode" onClick={() => setGameMode(false)}>
              Game mode
            </button>
          </Show>
          <span class="grow" data-tauri-drag-region />
          <button class="tool" title="Mini monitor: a small strip that stays on top" onClick={() => invoke('toggle_mini').catch((e) => say(String(e), true))}>
            <I name="mini" />
          </button>
          <Show when={live()}>
            <Choice
              label="Update speed"
              value={settings.rate}
              options={
                [
                  [500, 'Fast'],
                  [1000, 'Normal'],
                  [3000, 'Slow'],
                ] as const
              }
              set={(v) => setSettings('rate', v)}
            />
            <button class="tool" classList={{ on: paused() }} title={paused() ? 'Resume (Space)' : 'Pause (Space)'} onClick={() => setPaused(!paused())}>
              <I name={paused() ? 'play' : 'pause'} />
            </button>
          </Show>
          <div class="win-controls">
            <button title="Minimize" onClick={() => win.minimize()}>
              <I name="min" size={15} />
            </button>
            <button title="Maximize" onClick={() => win.toggleMaximize()}>
              <I name="max" size={13} />
            </button>
            <button class="win-close" title="Close" onClick={() => win.close()}>
              <I name="close" size={15} />
            </button>
          </div>
        </header>

        <main class="stage">
          <Switch>
            <Match when={tab() === 'processes'}>
              <Processes />
            </Match>
            <Match when={tab() === 'performance'}>
              <Performance />
            </Match>
            <Match when={tab() === 'cleaner'}>
              <Cleaner />
            </Match>
            <Match when={tab() === 'automation'}>
              <Automation />
            </Match>
            <Match when={tab() === 'startup'}>
              <Startup />
            </Match>
            <Match when={tab() === 'services'}>
              <Services />
            </Match>
            <Match when={tab() === 'settings'}>
              <Settings />
            </Match>
          </Switch>
        </main>
      </div>

      <Show when={menu()}>
        <div class="menu" ref={menuBox} style={{ left: `${menu()!.x}px`, top: `${menu()!.y}px` }}>
          <For each={menu()!.items}>
            {(item) => (
              <Show when={item.label} fallback={<hr />}>
                <button
                  classList={{ danger: item.danger }}
                  onClick={() => {
                    setMenu(null)
                    item.run?.()
                  }}
                >
                  <span class="menu-label">{item.label}</span>
                </button>
              </Show>
            )}
          </For>
        </div>
      </Show>

      <Show when={confirm()}>
        {(c) => (
          <div class="scrim" onPointerDown={(e) => e.target === e.currentTarget && setConfirm(null)}>
            <div class="dialog" role="dialog" aria-modal="true">
              <h3>{c().title}</h3>
              <p>{c().body}</p>
              <div class="dialog-buttons">
                <button class="btn" onClick={() => setConfirm(null)}>
                  Cancel
                </button>
                <button
                  class="btn"
                  classList={{ danger: c().danger, primary: !c().danger }}
                  ref={(el) => queueMicrotask(() => el.focus())}
                  onClick={() => {
                    const run = c().run
                    setConfirm(null)
                    run()
                  }}
                >
                  {c().action}
                </button>
              </div>
            </div>
          </div>
        )}
      </Show>

      <Show when={notice()}>
        <div class="toasts">
          <div class="toast" classList={{ error: notice()!.error }} role="status">
            <I name={notice()!.error ? 'warn' : 'check'} size={15} />
            <span class="toast-text">{notice()!.text}</span>
          </div>
        </div>
      </Show>
    </div>
  )
}
