import { For, Show } from 'solid-js'
import { drag } from '../lib/drag'
import { ipc } from '../lib/ipc'
import { HOME, base, samePath } from '../lib/paths'
import { settings } from '../lib/settings'
import { activePane, drives, newTab, places, setMenu, togglePin, type MenuItem } from '../lib/store'
import { driveName } from './HomeView'
import { Icon, KindIcon } from './Icon'

export function Sidebar() {
  const here = () => activePane().path()

  function Entry(p: { path: string; label: string; icon?: string; pinned?: boolean; meter?: number; title?: string }) {
    const menuItems = (): MenuItem[] => [
      { label: 'Open', icon: 'folder', run: () => activePane().navigate(p.path) },
      { label: 'Open in a new tab', icon: 'plus', run: () => newTab(p.path) },
      ...(p.path === HOME
        ? []
        : [
            {},
            ...(p.pinned ? [{ label: 'Unpin', icon: 'star', run: () => togglePin(p.path) }] : []),
            { label: 'Open a terminal here', icon: 'terminal', run: () => void ipc.openTerminal(p.path) },
            { label: 'Properties', icon: 'info', run: () => void ipc.showProperties(p.path) },
          ]),
    ]
    return (
      <button
        class="side-item"
        classList={{ on: samePath(here(), p.path), drop: drag()?.target === p.path }}
        data-drop={p.path === HOME ? undefined : p.path}
        title={p.title ?? p.path}
        onClick={(e) => (e.ctrlKey ? newTab(p.path) : activePane().navigate(p.path))}
        onAuxClick={(e) => e.button === 1 && newTab(p.path)}
        onContextMenu={(e) => {
          e.preventDefault()
          setMenu({ x: e.clientX, y: e.clientY, items: menuItems() })
        }}
      >
        <Show when={p.icon} fallback={<KindIcon kind="folder" size={16} />}>
          <Icon name={p.icon!} size={16} />
        </Show>
        <span class="side-label">{p.label}</span>
        <Show when={p.meter !== undefined}>
          <span class="meter mini" classList={{ full: p.meter! > 0.9 }}>
            <i style={{ transform: `scaleX(${p.meter})` }} />
          </span>
        </Show>
      </button>
    )
  }

  return (
    <nav class="sidebar">
      <Entry path={HOME} label="Home" icon="home" title="Drives and folders" />
      <For each={places()}>{(p) => <Entry path={p.path} label={p.name} icon={p.icon} />}</For>

      <Show when={settings.pins.length}>
        <h4>Pinned</h4>
        <For each={settings.pins}>{(path) => <Entry path={path} label={base(path)} pinned />}</For>
      </Show>

      <h4>Drives</h4>
      <For each={drives()}>
        {(d) => (
          <Entry
            path={d.path}
            label={driveName(d)}
            icon={d.kind === 2 ? 'usb' : 'drive'}
            meter={d.total ? (d.total - d.free) / d.total : undefined}
          />
        )}
      </For>
    </nav>
  )
}
