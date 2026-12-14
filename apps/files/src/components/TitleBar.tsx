import { getCurrentWindow } from '@tauri-apps/api/window'
import { For } from 'solid-js'
import { drag } from '../lib/drag'
import { HOME, base } from '../lib/paths'
import { setSettings, settings } from '../lib/settings'
import { activeTab, activeTabId, closeTab, newTab, setActiveTabId, setPaletteOpen, tabs, toggleSplit, type Tab } from '../lib/store'
import { Icon, KindIcon } from './Icon'

const win = getCurrentWindow()

export function TitleBar() {
  const shown = (tab: Tab) => tab.panes()[tab.active()] ?? tab.panes()[0]

  return (
    <header class="titlebar" data-tauri-drag-region>
      <button class="tool" classList={{ on: settings.sidebar }} title="Sidebar (Ctrl+B)" onClick={() => setSettings('sidebar', !settings.sidebar)}>
        <Icon name="sidebar" />
      </button>

      <div class="tabs" data-tauri-drag-region>
        <For each={tabs()}>
          {(tab) => {
            const path = () => shown(tab).path()
            return (
              <div
                class="tab"
                classList={{ on: tab.id === activeTabId(), drop: drag()?.target === path() && tab.id !== activeTabId() }}
                data-drop={path() === HOME || tab.id === activeTabId() ? undefined : path()}
                title={path() === HOME ? 'Home' : path()}
                onPointerDown={(e) => e.button === 0 && setActiveTabId(tab.id)}
                onAuxClick={(e) => e.button === 1 && closeTab(tab.id)}
              >
                {path() === HOME ? <Icon name="home" size={14} /> : <KindIcon kind="folder" size={15} />}
                <span class="tab-label">{base(path())}</span>
                {tab.panes().length > 1 && <Icon name="split" size={12} class="tab-split" />}
                <button
                  class="tab-close"
                  title="Close tab (Ctrl+W)"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={() => closeTab(tab.id)}
                >
                  <Icon name="close" size={12} />
                </button>
              </div>
            )
          }}
        </For>
        <button class="tool new-tab" title="New tab (Ctrl+T)" onClick={() => newTab(shown(activeTab()).path())}>
          <Icon name="plus" size={15} />
        </button>
      </div>

      <div class="title-tools">
        <button class="palette-hint" title="Commands and paths (Ctrl+K)" onClick={() => setPaletteOpen(true)}>
          <Icon name="search" size={13} />
          <span>Go to or run</span>
          <kbd>Ctrl K</kbd>
        </button>
        <button class="tool" classList={{ on: activeTab().panes().length > 1 }} title="Split view (Ctrl+\)" onClick={toggleSplit}>
          <Icon name="split" />
        </button>
        <button class="tool" classList={{ on: settings.preview }} title="Preview panel (Ctrl+P)" onClick={() => setSettings('preview', !settings.preview)}>
          <Icon name="panel" />
        </button>
      </div>

      <div class="win-controls">
        <button title="Minimize" onClick={() => win.minimize()}>
          <Icon name="min" size={15} />
        </button>
        <button title="Maximize" onClick={() => win.toggleMaximize()}>
          <Icon name="max" size={13} />
        </button>
        <button class="win-close" title="Close" onClick={() => win.close()}>
          <Icon name="close" size={15} />
        </button>
      </div>
    </header>
  )
}
