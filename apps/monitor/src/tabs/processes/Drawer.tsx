import { invoke } from '@tauri-apps/api/core'
import { For, Show, createEffect, createResource, createSignal, on, onCleanup } from 'solid-js'
import { appName, fmtBytes, fmtPct, sample, type Row } from '../../state'
import { AppIcon, Graph, I, copy, freeMemory, freeing } from '../../ui'
import type { Details } from './model'

const since = (seconds: number) => {
  const d = new Date(seconds * 1000)
  const today = d.toDateString() === new Date().toDateString()
  return `${today ? 'Today' : d.toLocaleDateString([], { day: 'numeric', month: 'short' })} at ${d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}`
}

/** Everything about one process (or the first of a group), kept live while it is open. */
export function Drawer(props: { row: Row; close: () => void; end: () => void; suspend: () => void; suspended: boolean; search: () => void }) {
  const [history, setHistory] = createSignal({ cpu: [] as number[], mem: [] as number[], gpu: [] as number[] })
  const [showLibraries, setShowLibraries] = createSignal(false)
  const [info, { refetch }] = createResource(
    () => props.row.pid,
    (pid) => invoke<Details | null>('details', { pid, deep: true }).catch(() => null),
  )
  const timer = setInterval(refetch, 3000)
  onCleanup(() => clearInterval(timer))

  // A different process starts with empty graphs.
  createEffect(
    on(
      () => props.row.key,
      () => setHistory({ cpu: [], mem: [], gpu: [] }),
    ),
  )
  createEffect(
    on(sample, () => {
      const r = props.row
      const add = (a: number[], v: number) => [...a.slice(-89), v]
      setHistory((h) => ({ cpu: add(h.cpu, r.cpu), mem: add(h.mem, r.mem), gpu: add(h.gpu, r.gpu) }))
    }),
  )
  const d = () => info.latest

  return (
    <aside class="drawer">
      <header>
        <AppIcon path={props.row.exe} size={28} />
        <div>
          <h3>{appName(props.row.name)}</h3>
          <p>{props.row.count > 1 ? `${props.row.count} processes, details of PID ${props.row.pid}` : `PID ${props.row.pid}`}</p>
        </div>
        <button class="tool" title="Close (Esc)" onClick={props.close}>
          <I name="close" size={15} />
        </button>
      </header>
      <div class="drawer-body">
        <div class="drawer-graphs">
          <div style={{ '--c': 'var(--k-folder)' }}>
            <span>
              Processor <b>{fmtPct(props.row.cpu)}</b>
            </span>
            <Graph a={history().cpu} max={Math.max(10, ...history().cpu) * 1.2} color="--k-folder" />
          </div>
          <div style={{ '--c': 'var(--k-video)' }}>
            <span>
              Memory <b>{fmtBytes(props.row.mem)}</b>
            </span>
            <Graph a={history().mem} color="--k-video" />
          </div>
          <Show when={history().gpu.some((v) => v > 0.05)}>
            <div style={{ '--c': 'var(--k-image)' }}>
              <span>
                Graphics <b>{fmtPct(props.row.gpu)}</b>
              </span>
              <Graph a={history().gpu} max={100} color="--k-image" />
            </div>
          </Show>
        </div>

        <div class="drawer-acts">
          <button class="btn danger small" onClick={props.end}>
            {props.row.count > 1 ? `End all ${props.row.count}` : 'End task'}
          </button>
          <button class="btn small" onClick={props.suspend}>
            {props.suspended ? 'Resume' : 'Suspend'}
          </button>
          <button class="btn small" disabled={freeing()} onClick={() => freeMemory(props.row)}>
            Free memory
          </button>
          <button class="btn small" onClick={props.search}>
            Search online
          </button>
        </div>

        <Show when={d()} fallback={<p class="hint">{info.loading ? 'Reading' : 'Windows hides this process’s details.'}</p>}>
          <dl class="facts">
            <dt>Started</dt>
            <dd>{d()!.started ? since(d()!.started) : 'Unknown'}</dd>
            <dt>Started by</dt>
            <dd>{d()!.parent_name ? `${appName(d()!.parent_name)} (${d()!.parent})` : d()!.parent ? `PID ${d()!.parent}, no longer running` : 'Windows'}</dd>
            <dt>Priority</dt>
            <dd>{d()!.priority || 'Hidden'}</dd>
            <dt>Threads</dt>
            <dd>{props.row.threads}</dd>
            <dt>Handles</dt>
            <dd>{d()!.handles || 'Hidden'}</dd>
            <Show when={props.row.gpuMem}>
              <dt>Graphics memory</dt>
              <dd>{fmtBytes(props.row.gpuMem)}</dd>
            </Show>
            <Show when={d()!.exe}>
              <dt>File</dt>
              <dd class="path">
                <button class="link" title="Show file location" onClick={() => void invoke('reveal', { path: d()!.exe })}>
                  {d()!.exe}
                </button>
              </dd>
            </Show>
            <Show when={d()!.cwd}>
              <dt>Working folder</dt>
              <dd class="path">{d()!.cwd}</dd>
            </Show>
            <Show when={d()!.cmd}>
              <dt>Command line</dt>
              <dd class="path">
                <button class="link" title="Copy" onClick={() => void copy(d()!.cmd, 'Command line')}>
                  {d()!.cmd}
                </button>
              </dd>
            </Show>
          </dl>

          <h4>
            Connections <em>{d()!.connections.length}</em>
          </h4>
          <Show when={d()!.connections.length} fallback={<p class="hint">No open TCP connections.</p>}>
            <ul class="conns">
              <For each={d()!.connections.slice(0, 40)}>
                {(c) => (
                  <li>
                    <span>{c.remote || `Port ${c.local.split(':').pop()}`}</span>
                    <em>{c.state}</em>
                  </li>
                )}
              </For>
            </ul>
          </Show>

          <h4>
            <button class="link" onClick={() => setShowLibraries(!showLibraries())}>
              {showLibraries() ? 'Hide' : 'Show'} loaded libraries
            </button>
            <em>{d()!.modules.length || 'Hidden'}</em>
          </h4>
          <Show when={showLibraries()}>
            <ul class="conns libs">
              <For each={d()!.modules}>{(m) => <li title={m}>{m.split('\\').pop()}</li>}</For>
            </ul>
          </Show>
        </Show>
      </div>
    </aside>
  )
}
