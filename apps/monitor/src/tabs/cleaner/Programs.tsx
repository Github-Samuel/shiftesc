import { invoke } from '@tauri-apps/api/core'
import { For, Show, createMemo, createResource, createSignal } from 'solid-js'
import { fmtBytes } from '../../state'
import { AppIcon, Choice, I, say, setConfirm } from '../../ui'

interface Program {
  id: string
  name: string
  version: string
  publisher: string
  bytes: number
  installed: string
  icon: string
}

type Order = 'size' | 'name' | 'newest'

export function Programs() {
  const [list, { refetch }] = createResource(() => invoke<Program[]>('programs'))
  const [order, setOrder] = createSignal<Order>('size')
  const [find, setFind] = createSignal('')

  const shown = createMemo(() => {
    const f = find().trim().toLowerCase()
    const all = (list() ?? []).filter((p) => !f || p.name.toLowerCase().includes(f) || p.publisher.toLowerCase().includes(f))
    if (order() === 'size') return all.sort((a, b) => b.bytes - a.bytes)
    if (order() === 'newest') return all.sort((a, b) => b.installed.localeCompare(a.installed))
    return all.sort((a, b) => a.name.localeCompare(b.name))
  })
  const total = () => (list() ?? []).reduce((n, p) => n + p.bytes, 0)

  const ask = (p: Program) =>
    setConfirm({
      title: `Uninstall ${p.name}?`,
      body: 'Its own uninstaller opens and asks whatever it needs to. ShiftEsc only starts it.',
      action: 'Uninstall',
      danger: true,
      run: () =>
        invoke('uninstall_program', { id: p.id })
          .then(() => say(`${p.name}'s uninstaller is open. Refresh this list when it is done.`))
          .catch((e) => say(`Couldn't start it: ${e}`, true)),
    })

  return (
    <div class="page list-page">
      <header class="list-head">
        <div>
          <h2>Programs</h2>
          <p>
            <Show when={list()} fallback="Reading">
              {list()!.length} desktop programs, {fmtBytes(total())} by their installers’ own count.
            </Show>{' '}
            Apps from the Microsoft Store are removed from Windows’ Settings.
          </p>
        </div>
        <label class="filter small">
          <I name="search" size={14} />
          <input placeholder="Find a program" value={find()} onInput={(e) => setFind(e.currentTarget.value)} spellcheck={false} />
        </label>
        <Choice
          label="Order"
          value={order()}
          options={
            [
              ['size', 'Largest'],
              ['newest', 'Newest'],
              ['name', 'A to Z'],
            ] as const
          }
          set={setOrder}
        />
        <button class="tool" title="Read the list again" onClick={() => refetch()}>
          <I name="refresh" />
        </button>
      </header>
      <div class="table programs">
        <div class="thead">
          <span>Program</span>
          <span>Version</span>
          <span>Installed</span>
          <span class="right">Size</span>
          <span />
        </div>
        <div class="tbody">
          <For each={shown()}>
            {(p) => (
              <div class="trow">
                <span class="cell-name">
                  <AppIcon path={p.icon} size={20} />
                  <span class="cell-name two">
                    <b>{p.name}</b>
                    <i>{p.publisher}</i>
                  </span>
                </span>
                <span class="cell-dim">{p.version}</span>
                <span class="cell-dim">{p.installed}</span>
                <span class="right">{p.bytes ? fmtBytes(p.bytes) : ''}</span>
                <span class="right">
                  <button class="mini" onClick={() => ask(p)}>
                    Uninstall
                  </button>
                </span>
              </div>
            )}
          </For>
          <Show when={list() && !shown().length}>
            <div class="empty">
              <h3>No program matches “{find()}”</h3>
              <p>Try part of its name or its publisher.</p>
            </div>
          </Show>
        </div>
      </div>
    </div>
  )
}
