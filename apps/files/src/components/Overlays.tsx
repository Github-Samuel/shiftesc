import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from 'solid-js'
import { commands, prettyKeys, type Command } from '../lib/actions'
import { drag } from '../lib/drag'
import { plural } from '../lib/format'
import { base } from '../lib/paths'
import { settings } from '../lib/settings'
import {
  dialog,
  dismissToast,
  menu,
  openLocation,
  paletteOpen,
  places,
  setMenu,
  setPaletteOpen,
  toasts,
} from '../lib/store'
import { Icon } from './Icon'

export function ContextMenu() {
  let box!: HTMLDivElement
  const [pos, setPos] = createSignal({ x: 0, y: 0 })

  createEffect(
    on(menu, (m) => {
      if (!m) return
      setPos({ x: m.x, y: m.y })
      queueMicrotask(() => {
        if (!box) return
        const r = box.getBoundingClientRect()
        setPos({
          x: Math.max(6, Math.min(m.x, innerWidth - r.width - 6)),
          y: Math.max(6, Math.min(m.y, innerHeight - r.height - 6)),
        })
      })
    }),
  )

  onMount(() => {
    const close = (e: Event) => {
      if (menu() && !(e.target instanceof Node && box?.contains(e.target))) setMenu(null)
    }
    window.addEventListener('pointerdown', close, true)
    window.addEventListener('blur', close)
    window.addEventListener('wheel', close, true)
    onCleanup(() => {
      window.removeEventListener('pointerdown', close, true)
      window.removeEventListener('blur', close)
      window.removeEventListener('wheel', close, true)
    })
  })

  return (
    <Show when={menu()}>
      <div class="menu" ref={box} style={{ left: `${pos().x}px`, top: `${pos().y}px` }} onContextMenu={(e) => e.preventDefault()}>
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
                <span class="menu-icon">{item.icon && <Icon name={item.icon} size={15} />}</span>
                <span class="menu-label">{item.label}</span>
                <Show when={item.keys}>
                  <kbd>{prettyKeys(item.keys!)}</kbd>
                </Show>
              </button>
            </Show>
          )}
        </For>
      </div>
    </Show>
  )
}

interface Choice {
  title: string
  hint?: string
  icon: string
  run: () => void
}

export function Palette() {
  const [query, setQuery] = createSignal('')
  const [index, setIndex] = createSignal(0)
  let input!: HTMLInputElement
  let list!: HTMLDivElement

  const choices = createMemo<Choice[]>(() => {
    const q = query().trim()
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean)
    const hit = (text: string) => terms.every((t) => text.toLowerCase().includes(t))
    const out: Choice[] = []
    if (/^([a-z]:|\\\\|%|~)/i.test(q)) {
      out.push({ title: `Go to ${q}`, icon: 'forward', hint: 'Enter', run: () => openLocation(q.replace(/^~/, places()[0]?.path ?? '')) })
    }
    const goTo = (path: string, title: string): Choice => ({ title, hint: path, icon: 'folder', run: () => openLocation(path) })
    for (const pin of settings.pins) if (hit(pin)) out.push(goTo(pin, base(pin)))
    for (const p of places()) if (hit(p.name)) out.push(goTo(p.path, p.name))
    for (const c of commands as Command[]) {
      if (c.id !== 'palette' && hit(c.title)) out.push({ title: c.title, hint: c.keys && prettyKeys(c.keys), icon: 'command', run: c.run })
    }
    return out.slice(0, 60)
  })

  createEffect(
    on(paletteOpen, (open) => {
      if (!open) return
      setQuery('')
      setIndex(0)
      queueMicrotask(() => input?.focus())
    }),
  )
  createEffect(on(query, () => setIndex(0)))
  createEffect(() => list?.children[index()]?.scrollIntoView({ block: 'nearest' }))

  const run = (c?: Choice) => {
    setPaletteOpen(false)
    c?.run()
  }

  return (
    <Show when={paletteOpen()}>
      <div class="scrim top" onPointerDown={(e) => e.target === e.currentTarget && setPaletteOpen(false)}>
        <div class="palette">
          <div class="palette-input">
            <Icon name="search" size={16} />
            <input
              ref={input}
              value={query()}
              spellcheck={false}
              placeholder="Run a command, or type a path like C:\Users"
              onInput={(e) => setQuery(e.currentTarget.value)}
              onKeyDown={(e) => {
                e.stopPropagation()
                const n = choices().length
                if (e.key === 'ArrowDown') (e.preventDefault(), setIndex((i) => (i + 1) % Math.max(1, n)))
                else if (e.key === 'ArrowUp') (e.preventDefault(), setIndex((i) => (i - 1 + n) % Math.max(1, n)))
                else if (e.key === 'Enter') run(choices()[index()])
                else if (e.key === 'Escape') setPaletteOpen(false)
              }}
              onBlur={() => setPaletteOpen(false)}
            />
          </div>
          <div class="palette-list" ref={list}>
            <For each={choices()} fallback={<p class="palette-none">No command or pinned folder matches that.</p>}>
              {(c, i) => (
                <button classList={{ on: i() === index() }} onPointerDown={(e) => (e.preventDefault(), run(c))} onPointerMove={() => setIndex(i())}>
                  <Icon name={c.icon} size={15} />
                  <span class="palette-title">{c.title}</span>
                  <Show when={c.hint}>
                    <span class="palette-hint-text">{c.hint}</span>
                  </Show>
                </button>
              )}
            </For>
          </div>
        </div>
      </div>
    </Show>
  )
}

export function Dialog() {
  let input: HTMLInputElement | undefined
  let box!: HTMLDivElement

  createEffect(
    on(dialog, (d) => {
      if (!d) return
      queueMicrotask(() => {
        if (input) {
          input.focus()
          input.select()
        } else box?.querySelector<HTMLButtonElement>('button:last-of-type')?.focus()
      })
    }),
  )

  const done = (button: string | null) => dialog()?.resolve(button ? { button, text: input?.value ?? '' } : null)

  return (
    <Show when={dialog()}>
      {(d) => (
        <div class="scrim" onPointerDown={(e) => e.target === e.currentTarget && done(null)}>
          <div
            class="dialog"
            ref={box}
            role="dialog"
            aria-modal="true"
            onKeyDown={(e) => {
              e.stopPropagation()
              if (e.key === 'Escape') done(null)
              else if (e.key === 'Enter' && d().input) done(d().buttons[d().buttons.length - 1].value)
            }}
          >
            <h3>{d().title}</h3>
            <Show when={d().body}>
              <p>{d().body}</p>
            </Show>
            <Show when={d().input}>
              <input ref={input} value={d().input!.value} placeholder={d().input!.placeholder} spellcheck={false} />
            </Show>
            <div class="dialog-buttons">
              <For each={d().buttons}>
                {(b) => (
                  <button class="btn" classList={{ primary: b.kind === 'primary', danger: b.kind === 'danger' }} onClick={() => done(b.value)}>
                    {b.label}
                  </button>
                )}
              </For>
            </div>
          </div>
        </div>
      )}
    </Show>
  )
}

export function Toasts() {
  return (
    <div class="toasts">
      <For each={toasts()}>
        {(t) => (
          <div class="toast" classList={{ error: t.kind === 'error', job: t.kind === 'job' }} role={t.kind === 'error' ? 'alert' : 'status'}>
            <div class="toast-row">
              <span class="toast-text">{t.text}</span>
              <Show when={t.cancel} fallback={t.kind !== 'job' && <button class="toast-x" title="Dismiss" onClick={() => dismissToast(t.id)}><Icon name="close" size={12} /></button>}>
                <button class="link" onClick={() => t.cancel!()}>
                  Cancel
                </button>
              </Show>
            </div>
            <Show when={t.detail}>
              <span class="toast-detail">{t.detail}</span>
            </Show>
            <Show when={t.kind === 'job'}>
              <span class="meter" classList={{ unknown: t.progress === undefined }}>
                <i style={{ transform: `scaleX(${t.progress ?? 1})` }} />
              </span>
            </Show>
          </div>
        )}
      </For>
    </div>
  )
}

export function DragGhost() {
  return (
    <Show when={drag()}>
      {(d) => (
        <div class="ghost" classList={{ ok: !!d().target }} style={{ transform: `translate(${d().x + 14}px, ${d().y + 16}px)` }}>
          <Show when={d().target} fallback={plural(d().paths.length, 'item')}>
            {d().external ? 'Copy' : d().moves ? 'Move' : 'Copy'} {plural(d().paths.length, 'item')} to {base(d().target!)}
          </Show>
        </div>
      )}
    </Show>
  )
}
