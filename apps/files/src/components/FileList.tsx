import { For, Match, Show, Switch, createEffect, createMemo, createSignal, on, onCleanup, onMount } from 'solid-js'
import { commitRename, folderMenu, itemMenu, openItem } from '../lib/actions'
import { armDrag, drag, wasDrag } from '../lib/drag'
import { fmtDate, fmtSize } from '../lib/format'
import { thumbUrl } from '../lib/ipc'
import { hasOwnIcon, hasThumb, kindLabel } from '../lib/kinds'
import type { Item, Pane, SortKey } from '../lib/pane'
import { HOME } from '../lib/paths'
import { settings } from '../lib/settings'
import { cutPaths, focusPane, newTab, setMenu } from '../lib/store'
import { Icon, KindIcon } from './Icon'

const ROW = 30
const TILE_W = 118
const TILE_H = 136

export function FileList(props: { pane: Pane }) {
  const pane = props.pane
  let scroller!: HTMLDivElement
  const [top, setTop] = createSignal(0)
  const [height, setHeight] = createSignal(600)
  const [width, setWidth] = createSignal(800)

  const grid = () => pane.view() === 'grid'
  const cols = createMemo(() => (grid() ? Math.max(1, Math.floor((width() - 20) / TILE_W)) : 1))
  const lineH = () => (grid() ? TILE_H : ROW)
  const lines = createMemo(() => Math.ceil(pane.rows().length / cols()))
  const range = createMemo(
    () => ({
      first: Math.max(0, Math.floor(top() / lineH()) - 6),
      last: Math.min(lines(), Math.ceil((top() + height()) / lineH()) + 6),
    }),
    undefined,
    { equals: (a, b) => a.first === b.first && a.last === b.last },
  )
  const visible = createMemo(() => pane.rows().slice(range().first * cols(), range().last * cols()))

  createEffect(() => {
    pane.cols = cols()
    pane.pageRows = Math.max(1, Math.floor(height() / lineH()) - 1)
  })

  pane.reveal = (index) => {
    const y = Math.floor(index / cols()) * lineH()
    if (y < scroller.scrollTop) scroller.scrollTop = y
    else if (y + lineH() > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = y + lineH() - scroller.clientHeight
  }

  onMount(() => {
    const ro = new ResizeObserver(() => {
      setHeight(scroller.clientHeight)
      setWidth(scroller.clientWidth)
    })
    ro.observe(scroller)
    onCleanup(() => ro.disconnect())
  })

  createEffect(
    on([pane.path, pane.view, () => pane.search()?.query], () => {
      scroller.scrollTop = 0
      setTop(0)
    }),
  )

  const selectedAt = (it: Item) => pane.selection().has(it.path)

  const handlers = (it: Item) => ({
    onPointerDown: (e: PointerEvent) => {
      focusPane(pane)
      if (pane.renaming() === it.path) return
      if (!e.ctrlKey && !e.shiftKey && !selectedAt(it)) pane.selectOnly(it.path)
      if (e.button === 0) armDrag(e, () => pane.selected().map((s) => s.path))
    },
    onClick: (e: MouseEvent) => {
      if (wasDrag() || pane.renaming() === it.path) return
      if (e.ctrlKey) pane.toggle(it.path)
      else if (e.shiftKey) pane.rangeTo(it.path)
      else pane.selectOnly(it.path)
    },
    onDblClick: (e: MouseEvent) => {
      if (!e.ctrlKey && !e.shiftKey && pane.renaming() !== it.path) openItem(pane, it)
    },
    onAuxClick: (e: MouseEvent) => {
      if (e.button === 1 && it.dir) newTab(it.path)
    },
    onContextMenu: (e: MouseEvent) => {
      e.preventDefault()
      e.stopPropagation()
      setMenu({ x: e.clientX, y: e.clientY, items: itemMenu(pane, it) })
    },
  })

  const rowClass = (it: Item, baseClass: string) => ({
    [baseClass]: true,
    selected: selectedAt(it),
    cursor: pane.cursor() === it.path,
    drop: it.dir && drag()?.target === it.path,
    dim: !!(it.attrs & 0x2) || cutPaths().has(it.path),
  })

  function NameEdit(p: { item: Item }) {
    let input!: HTMLInputElement
    let done = false
    const finish = (save: boolean) => {
      if (done) return
      done = true
      if (save) commitRename(pane, p.item, input.value)
      else pane.setRenaming(null)
    }
    onMount(() => {
      input.focus()
      const dot = p.item.dir ? -1 : p.item.name.lastIndexOf('.')
      input.setSelectionRange(0, dot > 0 ? dot : p.item.name.length)
    })
    return (
      <input
        ref={input}
        class="rename"
        value={p.item.name}
        spellcheck={false}
        onPointerDown={(e) => e.stopPropagation()}
        onDblClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation()
          if (e.key === 'Enter') finish(true)
          else if (e.key === 'Escape') finish(false)
        }}
        onBlur={() => finish(true)}
      />
    )
  }

  function Glyph(p: { item: Item; size: number; thumb: boolean }) {
    const [failed, setFailed] = createSignal(false)
    const wantsImage = () => (p.thumb ? hasThumb(p.item.kind, p.item.ext) : hasOwnIcon(p.item.ext))
    return (
      <Show when={wantsImage() && !failed()} fallback={<KindIcon kind={p.item.kind} size={p.size} />}>
        <img
          class={p.thumb ? 'thumb' : 'own-icon'}
          src={thumbUrl(p.item.path, p.thumb ? 192 : 32, p.item.modified)}
          width={p.thumb ? undefined : p.size}
          height={p.thumb ? undefined : p.size}
          loading="lazy"
          draggable={false}
          onError={() => setFailed(true)}
        />
      </Show>
    )
  }

  function ListRow(p: { item: Item }) {
    const it = p.item
    const size = () => pane.sizeOf(it)
    const share = () => {
      const s = size()
      const max = pane.maxSize()
      return s && max ? Math.max(0.04, s / max) : 0
    }
    return (
      <div classList={rowClass(it, 'row')} data-drop={it.dir ? it.path : undefined} {...handlers(it)}>
        <span class="c-name">
          <Glyph item={it} size={18} thumb={false} />
          <Show when={pane.renaming() === it.path} fallback={<span class="name">{it.name}</span>}>
            <NameEdit item={it} />
          </Show>
          <Show when={pane.search()}>
            <span class="where">{it.where.slice(pane.path().length).replace(/^\\/, '') || '.'}</span>
          </Show>
        </span>
        <span class="c-date">{fmtDate(it.modified)}</span>
        <span class="c-kind">{kindLabel(it.kind, it.ext)}</span>
        <span class="c-size">
          <Show when={size() !== undefined} fallback={<em>{it.dir && settings.folderSizes && !pane.search() ? '…' : ''}</em>}>
            <span class="track">
              <i style={{ transform: `scaleX(${share()})` }} />
            </span>
            <b>{fmtSize(size()!)}</b>
          </Show>
        </span>
      </div>
    )
  }

  function Tile(p: { item: Item }) {
    const it = p.item
    return (
      <div classList={rowClass(it, 'tile')} data-drop={it.dir ? it.path : undefined} {...handlers(it)} title={it.name}>
        <span class="tile-art">
          <Glyph item={it} size={56} thumb />
        </span>
        <Show when={pane.renaming() === it.path} fallback={<span class="name">{it.name}</span>}>
          <NameEdit item={it} />
        </Show>
      </div>
    )
  }

  const Header = (p: { k: SortKey; label: string; class: string }) => (
    <button class={`col ${p.class}`} classList={{ on: pane.sort().key === p.k }} onClick={() => pane.toggleSort(p.k)}>
      {p.label}
      <Show when={pane.sort().key === p.k}>
        <Icon name="down" size={12} class={pane.sort().dir === 1 ? 'flip' : ''} />
      </Show>
    </button>
  )

  const onBackground = (e: MouseEvent) => e.target === scroller || (e.target as HTMLElement).classList.contains('spacer')

  return (
    <div class="filelist" classList={{ 'is-grid': grid() }}>
      <div class="cols">
        <Header k="name" label="Name" class="c-name" />
        <Header k="modified" label="Modified" class="c-date" />
        <Header k="kind" label="Kind" class="c-kind" />
        <Header k="size" label="Size" class="c-size" />
      </div>
      <div
        ref={scroller}
        class="scroller"
        classList={{ drop: drag()?.target === pane.path() && pane.path() !== HOME }}
        data-drop={pane.search() ? undefined : pane.path()}
        onScroll={() => setTop(scroller.scrollTop)}
        onPointerDown={(e) => {
          focusPane(pane)
          if (onBackground(e) && e.button === 0) pane.clearSelection()
        }}
        onContextMenu={(e) => {
          e.preventDefault()
          if (onBackground(e)) pane.clearSelection()
          setMenu({ x: e.clientX, y: e.clientY, items: folderMenu(pane) })
        }}
      >
        <div class="spacer" style={{ height: `${lines() * lineH() + 8}px` }}>
          <div
            class="window"
            style={{
              transform: `translateY(${range().first * lineH()}px)`,
              'grid-template-columns': grid() ? `repeat(${cols()}, ${TILE_W}px)` : undefined,
            }}
          >
            <Show when={grid()} fallback={<For each={visible()}>{(it) => <ListRow item={it} />}</For>}>
              <For each={visible()}>{(it) => <Tile item={it} />}</For>
            </Show>
          </div>
        </div>
        <Show when={!pane.rows().length}>
          <div class="empty">
            <Switch>
              <Match when={pane.loading()}>
                <p class="late">Reading folder</p>
              </Match>
              <Match when={pane.error()}>
                <h3>Can't open this folder</h3>
                <p>{pane.error()}</p>
                <button class="btn" onClick={() => pane.up()}>
                  Go up a level
                </button>
              </Match>
              <Match when={pane.search()?.running}>
                <p>Searching</p>
              </Match>
              <Match when={pane.search()}>
                <h3>Nothing found</h3>
                <p>No names in this folder or its subfolders contain "{pane.search()!.query}".</p>
              </Match>
              <Match when={pane.filter().trim()}>
                <h3>No matches here</h3>
                <p>Press Enter to look for "{pane.filter().trim()}" in subfolders too.</p>
              </Match>
              <Match when={pane.items().length}>
                <h3>Only hidden files here</h3>
                <p>Press Ctrl+H to show them.</p>
              </Match>
              <Match when={true}>
                <h3>Empty folder</h3>
                <p>Drop files here, or press Ctrl+Shift+N for a new folder.</p>
              </Match>
            </Switch>
          </div>
        </Show>
      </div>
    </div>
  )
}
