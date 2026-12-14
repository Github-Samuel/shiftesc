import { For, Show } from 'solid-js'
import { drag } from '../lib/drag'
import { fmtSize } from '../lib/format'
import type { Drive } from '../lib/ipc'
import type { Pane } from '../lib/pane'
import { base } from '../lib/paths'
import { settings } from '../lib/settings'
import { drives, newTab, places, setMenu, togglePin } from '../lib/store'
import { Icon, KindIcon } from './Icon'

export const driveName = (d: Drive) =>
  `${d.label || (d.kind === 2 ? 'Removable drive' : d.kind === 4 ? 'Network drive' : d.kind === 5 ? 'Disc drive' : 'Local disk')} (${d.path.slice(0, 2)})`

export function HomeView(props: { pane: Pane }) {
  const go = (path: string) => (e: MouseEvent) => (e.ctrlKey ? newTab(path) : props.pane.navigate(path))
  const aux = (path: string) => (e: MouseEvent) => e.button === 1 && newTab(path)

  return (
    <div class="home">
      <h2>Drives</h2>
      <div class="drive-grid">
        <For each={drives()}>
          {(d) => {
            const used = () => (d.total ? (d.total - d.free) / d.total : 0)
            return (
              <button class="drive" classList={{ drop: drag()?.target === d.path }} data-drop={d.path} onClick={go(d.path)} onAuxClick={aux(d.path)}>
                <Icon name={d.kind === 2 ? 'usb' : 'drive'} size={22} />
                <span class="drive-body">
                  <span class="drive-name">{driveName(d)}</span>
                  <Show when={d.total} fallback={<span class="drive-free">No disk in the drive</span>}>
                    <span class="meter" classList={{ full: used() > 0.9 }}>
                      <i style={{ transform: `scaleX(${used()})` }} />
                    </span>
                    <span class="drive-free">
                      {fmtSize(d.free)} free of {fmtSize(d.total)}
                    </span>
                  </Show>
                </span>
              </button>
            )
          }}
        </For>
      </div>

      <h2>Folders</h2>
      <div class="place-grid">
        <For each={places()}>
          {(p) => (
            <button class="place" classList={{ drop: drag()?.target === p.path }} data-drop={p.path} onClick={go(p.path)} onAuxClick={aux(p.path)}>
              <Icon name={p.icon} size={18} />
              {p.name}
            </button>
          )}
        </For>
      </div>

      <Show when={settings.pins.length}>
        <h2>Pinned</h2>
        <div class="place-grid">
          <For each={settings.pins}>
            {(path) => (
              <button
                class="place"
                classList={{ drop: drag()?.target === path }}
                data-drop={path}
                title={path}
                onClick={go(path)}
                onAuxClick={aux(path)}
                onContextMenu={(e) => {
                  e.preventDefault()
                  setMenu({ x: e.clientX, y: e.clientY, items: [{ label: 'Unpin', icon: 'star', run: () => togglePin(path) }] })
                }}
              >
                <KindIcon kind="folder" size={18} />
                {base(path)}
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  )
}
