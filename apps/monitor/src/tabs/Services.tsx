import { invoke } from '@tauri-apps/api/core'
import { For, Show, createMemo, createSignal, onCleanup } from 'solid-js'
import { createStore, reconcile } from 'solid-js/store'
import { filter } from '../state'
import { AdminBanner, Choice, I, copy, openMenu, say } from '../ui'

interface Service {
  name: string
  display: string
  state: 'running' | 'stopped' | 'starting' | 'stopping' | 'paused'
  start: 'auto' | 'manual' | 'disabled' | ''
  pid: number
}

type Which = 'all' | 'running' | 'stopped'

const startNames = { auto: 'Automatic', manual: 'When needed', disabled: 'Turned off', '': '' }
const stateNames = { running: 'Running', stopped: 'Stopped', starting: 'Starting', stopping: 'Stopping', paused: 'Paused' }
const doing = { start: 'Starting', stop: 'Stopping', restart: 'Restarting' }
const done = { start: 'started', stop: 'stopped', restart: 'restarted' }

export function Services() {
  // A store keyed by name, so a refresh updates rows in place instead of rebuilding them.
  const [list, setList] = createStore<Service[]>([])
  const [loaded, setLoaded] = createSignal(false)
  const refetch = () =>
    invoke<Service[]>('services')
      .then((all) => setList(reconcile(all, { key: 'name' })))
      .catch((e) => say(`Couldn't read the services: ${e}`, true))
      .finally(() => setLoaded(true))
  refetch()
  const [show, setShow] = createSignal<Which>('all')
  /** The service an action is running on, and which action. */
  const [busy, setBusy] = createSignal<{ name: string; action: keyof typeof doing } | null>(null)
  const timer = setInterval(() => !busy() && refetch(), 5000)
  onCleanup(() => clearInterval(timer))

  const shown = createMemo(() => {
    const f = filter().trim().toLowerCase()
    return list.filter((s) => (show() === 'all' || (show() === 'running') === (s.state !== 'stopped')) && (!f || s.display.toLowerCase().includes(f) || s.name.toLowerCase().includes(f)))
  })
  const running = () => list.filter((s) => s.state === 'running').length

  async function control(service: Service, action: keyof typeof doing) {
    setBusy({ name: service.name, action })
    try {
      await invoke('control_service', { name: service.name, action })
      say(`${service.display} ${done[action]}.`)
    } catch (e) {
      say(`${service.display} wasn't ${done[action]}: ${e}.`, true)
    } finally {
      setBusy(null)
      refetch()
    }
  }

  async function setStart(service: Service, start: 'auto' | 'manual' | 'disabled') {
    try {
      await invoke('set_service_start', { name: service.name, start })
      say(`${service.display} now starts: ${startNames[start].toLowerCase()}.`)
    } catch (e) {
      say(`${service.display} wasn't changed: ${e}.`, true)
    }
    refetch()
  }

  return (
    <div class="page list-page">
      <header class="list-head">
        <div>
          <h2>Services</h2>
          <p>
            <Show when={loaded()} fallback="Reading">
              {list.length} background services, {running()} running.
            </Show>{' '}
            Windows and apps rely on these, so stop one only if you know what it does. Right-click one to change how it starts.
          </p>
        </div>
        <Choice
          label="Which services to list"
          value={show()}
          options={
            [
              ['all', 'All'],
              ['running', 'Running'],
              ['stopped', 'Stopped'],
            ] as const
          }
          set={setShow}
        />
        <button class="tool" title="Read the list again" onClick={() => refetch()}>
          <I name="refresh" />
        </button>
      </header>
      <AdminBanner>Starting and stopping most services needs ShiftEsc to run as administrator.</AdminBanner>
      <div class="table services">
        <div class="thead">
          <span>Service</span>
          <span>State</span>
          <span>Starts</span>
          <span class="right">PID</span>
          <span />
        </div>
        <div class="tbody">
          <For each={shown()}>
            {(service) => {
              const active = () => (busy()?.name === service.name ? busy()!.action : null)
              return (
                <div
                  class="trow"
                  classList={{ dim: service.state === 'stopped' }}
                  onContextMenu={(e) =>
                    openMenu(e, [
                      { label: 'Copy service name', run: () => void copy(service.name, 'Service name') },
                      {},
                      ...(['auto', 'manual', 'disabled'] as const)
                        .filter((start) => start !== service.start)
                        .map((start) => ({ label: `Start: ${startNames[start].toLowerCase()}`, danger: start === 'disabled', run: () => void setStart(service, start) })),
                    ])
                  }
                >
                  <span class="cell-name two">
                    <b>{service.display}</b>
                    <i>{service.name}</i>
                  </span>
                  <span>
                    <em class="pill" classList={{ [service.state]: true }}>
                      {active() ? doing[active()!] : stateNames[service.state]}
                    </em>
                  </span>
                  <span class="cell-dim">{startNames[service.start]}</span>
                  <span class="cell-dim right">{service.pid || ''}</span>
                  <span class="acts">
                    <Show
                      when={service.state === 'stopped'}
                      fallback={
                        <>
                          <button class="mini" disabled={!!busy()} onClick={() => control(service, 'restart')}>
                            Restart
                          </button>
                          <button class="mini" disabled={!!busy()} onClick={() => control(service, 'stop')}>
                            Stop
                          </button>
                        </>
                      }
                    >
                      <button class="mini" disabled={!!busy() || service.start === 'disabled'} onClick={() => control(service, 'start')}>
                        Start
                      </button>
                    </Show>
                  </span>
                </div>
              )
            }}
          </For>
          <Show when={loaded() && !shown().length}>
            <div class="empty">
              <h3>No service matches</h3>
              <p>Try part of its name, or list all of them.</p>
            </div>
          </Show>
        </div>
      </div>
    </div>
  )
}
