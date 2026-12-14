import { invoke } from '@tauri-apps/api/core'
import { For, Show, createMemo, createResource } from 'solid-js'
import { filter } from '../state'
import { AppIcon, I, Switch, copy, openMenu, restartAsAdmin, say } from '../ui'

/** What an app cost while Windows started, as Windows measured it. */
interface Impact {
  path: string
  cpu_ms: number
  disk_bytes: number
}

const MB = 1024 * 1024
/** The same bands Windows' own Task Manager uses. */
const level = (i: Impact) => (i.cpu_ms > 1000 || i.disk_bytes > 3 * MB ? 'High' : i.cpu_ms > 300 || i.disk_bytes > 0.3 * MB ? 'Medium' : 'Low')

interface StartupApp {
  id: string
  name: string
  command: string
  path: string
  source: string
  enabled: boolean
  admin: boolean
}

export function Startup() {
  const [list, { refetch, mutate }] = createResource(() => invoke<StartupApp[]>('startup_apps'))
  const shown = createMemo(() => {
    const f = filter().trim().toLowerCase()
    return (list() ?? []).filter((a) => !f || a.name.toLowerCase().includes(f) || a.command.toLowerCase().includes(f))
  })
  const on = () => (list() ?? []).filter((a) => a.enabled).length
  // Either the records, or why there are none.
  const [impact] = createResource(() => invoke<Impact[]>('startup_impact').catch((e) => String(e)))
  const impactOf = (app: StartupApp) => {
    const all = impact()
    if (!Array.isArray(all)) return undefined
    const path = app.path.toLowerCase()
    const file = path.split('\\').pop()
    return all.find((i) => i.path === path) ?? all.find((i) => i.path.split('\\').pop() === file)
  }

  async function toggle(app: StartupApp, enabled: boolean) {
    try {
      await invoke('set_startup', { id: app.id, enabled })
      mutate((all) => all?.map((a) => (a.id === app.id ? { ...a, enabled } : a)))
      say(enabled ? `${app.name} starts with Windows again.` : `${app.name} no longer starts with Windows.`)
    } catch (e) {
      say(`Couldn't change ${app.name}: ${e}.`, true)
    }
  }

  return (
    <div class="page list-page">
      <header class="list-head">
        <div>
          <h2>Startup</h2>
          <p>
            <Show when={list()} fallback="Reading">
              {list()!.length} apps are set to start with Windows, {on()} of them turned on.
            </Show>{' '}
            Turning one off keeps it installed and takes effect at the next sign-in.
            <Show when={impact() === 'admin'}>
              {' '}
              Windows only shows how much each one slows startup to an administrator.{' '}
              <button class="link" onClick={restartAsAdmin}>
                Restart as administrator
              </button>
            </Show>
          </p>
        </div>
        <button class="tool" title="Read the list again" onClick={() => refetch()}>
          <I name="refresh" />
        </button>
      </header>
      <div class="table startup">
        <div class="thead">
          <span>App</span>
          <span>Runs</span>
          <span>Set for</span>
          <span>Startup impact</span>
          <span>Starts</span>
        </div>
        <div class="tbody">
          <For each={shown()}>
            {(app) => (
              <div
                class="trow"
                classList={{ dim: !app.enabled }}
                onContextMenu={(e) =>
                  openMenu(e, [
                    { label: 'Show file location', run: () => void invoke('reveal', { path: app.path }) },
                    { label: 'Copy command', run: () => void copy(app.command, 'Command') },
                  ])
                }
              >
                <span class="cell-name">
                  <AppIcon path={app.path} size={20} />
                  <b>{app.name}</b>
                </span>
                <span class="cell-dim" title={app.command}>
                  {app.command}
                </span>
                <span class="cell-dim">{app.source}</span>
                <span class="cell-dim">
                  <Show when={impactOf(app)} fallback={Array.isArray(impact()) ? 'Not measured' : ''}>
                    {(i) => (
                      <em
                        class={`impact ${level(i()).toLowerCase()}`}
                        title={`${(i().cpu_ms / 1000).toFixed(1)} s of processor and ${(i().disk_bytes / MB).toFixed(1)} MB of disk at the last startup`}
                      >
                        {level(i())}
                      </em>
                    )}
                  </Show>
                </span>
                <span>
                  <Switch on={app.enabled} set={(v) => toggle(app, v)} label={`Start ${app.name} with Windows`} />
                </span>
              </div>
            )}
          </For>
          <Show when={list() && !shown().length}>
            <div class="empty">
              <h3>{filter() ? `No startup app matches "${filter()}"` : 'Nothing starts with Windows'}</h3>
              <p>{filter() ? 'Try part of its name or its file.' : 'Apps that add themselves show up here.'}</p>
            </div>
          </Show>
        </div>
      </div>
    </div>
  )
}
