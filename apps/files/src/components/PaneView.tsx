import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from 'solid-js'
import { drag } from '../lib/drag'
import { fmtSize, plural } from '../lib/format'
import type { Pane } from '../lib/pane'
import { HOME, crumbs } from '../lib/paths'
import { setSettings, settings } from '../lib/settings'
import { activePane, drives, focusPane, isPinned, openLocation, togglePin } from '../lib/store'
import { FileList } from './FileList'
import { HomeView } from './HomeView'
import { Icon } from './Icon'

export function PaneView(props: { pane: Pane; split: boolean }) {
  const pane = props.pane
  const isActive = () => activePane() === pane
  const [editing, setEditing] = createSignal(false)
  let crumbBox!: HTMLDivElement
  let pathInput!: HTMLInputElement
  let filterInput!: HTMLInputElement

  const trail = createMemo(() => crumbs(pane.path()))
  // Long paths keep their end in view: the folder you're in matters more than the drive.
  const showTail = () => crumbBox && (crumbBox.scrollLeft = crumbBox.scrollWidth)
  createEffect(on([trail, editing], () => queueMicrotask(showTail)))
  let paneEl!: HTMLElement
  onMount(() => {
    const ro = new ResizeObserver(showTail)
    ro.observe(paneEl)
    onCleanup(() => ro.disconnect())
  })

  const editPath = () => {
    setEditing(true)
    queueMicrotask(() => {
      pathInput.value = pane.path() === HOME ? '' : pane.path()
      pathInput.focus()
      pathInput.select()
    })
  }

  onMount(() => {
    const onEdit = () => isActive() && editPath()
    const onFilter = () => {
      if (!isActive()) return
      filterInput.focus()
      filterInput.select()
    }
    window.addEventListener('helm:edit-path', onEdit)
    window.addEventListener('helm:focus-filter', onFilter)
    onCleanup(() => {
      window.removeEventListener('helm:edit-path', onEdit)
      window.removeEventListener('helm:focus-filter', onFilter)
    })
  })

  const status = createMemo(() => {
    const rows = pane.rows()
    const sel = pane.selected()
    const parts = [plural(rows.length, 'item')]
    const hiddenCount = pane.items().length - rows.length
    if (hiddenCount > 0 && !pane.filter() && !pane.search()) parts.push(`${hiddenCount.toLocaleString()} hidden`)
    if (sel.length) {
      let bytes = 0
      let unknown = false
      for (const it of sel) {
        const s = pane.sizeOf(it)
        if (s === undefined) unknown = true
        else bytes += s
      }
      parts.push(`${sel.length.toLocaleString()} selected`, `${unknown ? 'over ' : ''}${fmtSize(bytes)}`)
    }
    return parts.join(', ')
  })

  const drive = createMemo(() => drives().find((d) => pane.path().toLowerCase().startsWith(d.path.toLowerCase())))

  return (
    <section ref={paneEl} class="pane" classList={{ active: isActive() && props.split }} onPointerDown={() => focusPane(pane)}>
      <header class="toolbar">
        <div class="nav">
          <button class="tool" title="Back (Alt+Left)" disabled={!pane.canBack()} onClick={() => pane.back()}>
            <Icon name="back" />
          </button>
          <button class="tool" title="Forward (Alt+Right)" disabled={!pane.canForward()} onClick={() => pane.forward()}>
            <Icon name="forward" />
          </button>
          <button class="tool" title="Up (Alt+Up)" disabled={pane.path() === HOME} onClick={() => pane.up()}>
            <Icon name="up" />
          </button>
        </div>

        <div class="pathbar" classList={{ editing: editing() }}>
          <Show
            when={editing()}
            fallback={
              <div class="crumbs" ref={crumbBox} onClick={(e) => e.target === crumbBox && editPath()} title="Click to type a path (Ctrl+L)">
                <For each={trail()}>
                  {(c, i) => (
                    <>
                      <Show when={i() > 0}>
                        <Icon name="chevron" size={12} class="sep" />
                      </Show>
                      <button
                        class="crumb"
                        classList={{ last: i() === trail().length - 1, drop: drag()?.target === c.path }}
                        data-drop={c.path === HOME ? undefined : c.path}
                        onClick={() => pane.navigate(c.path)}
                      >
                        <Show when={c.path === HOME} fallback={c.label}>
                          <Icon name="home" size={14} />
                        </Show>
                      </button>
                    </>
                  )}
                </For>
              </div>
            }
          >
            <input
              ref={pathInput}
              class="path-input"
              spellcheck={false}
              placeholder="Type or paste a path"
              onKeyDown={(e) => {
                e.stopPropagation()
                if (e.key === 'Enter') {
                  setEditing(false)
                  if (pathInput.value.trim()) openLocation(pathInput.value, { pane })
                } else if (e.key === 'Escape') setEditing(false)
              }}
              onBlur={() => setEditing(false)}
            />
          </Show>
          <Show when={pane.path() !== HOME && !editing()}>
            <button
              class="tool pin"
              classList={{ on: isPinned(pane.path()) }}
              title={isPinned(pane.path()) ? 'Unpin from sidebar (Ctrl+D)' : 'Pin to sidebar (Ctrl+D)'}
              onClick={() => togglePin(pane.path())}
            >
              <Icon name="star" size={14} />
            </button>
          </Show>
        </div>

        <label class="filter" classList={{ searching: !!pane.search() }}>
          <Icon name="search" size={14} />
          <input
            ref={filterInput}
            value={pane.filter()}
            spellcheck={false}
            placeholder={pane.path() === HOME ? 'Open a folder to filter' : 'Filter, Enter to search inside'}
            disabled={pane.path() === HOME}
            onInput={(e) => {
              pane.setFilter(e.currentTarget.value)
              if (!e.currentTarget.value && pane.search()) pane.clearSearch()
            }}
            onKeyDown={(e) => {
              e.stopPropagation()
              if (e.key === 'Enter') pane.runSearch(pane.filter())
              else if (e.key === 'Escape') {
                if (pane.search()) pane.clearSearch()
                else pane.setFilter('')
                filterInput.blur()
              } else if (e.key === 'ArrowDown') {
                filterInput.blur()
                pane.moveCursor(1, false)
                e.preventDefault()
              }
            }}
          />
          <Show when={pane.filter() || pane.search()}>
            <button
              class="clear"
              title="Clear (Esc)"
              onClick={() => {
                if (pane.search()) pane.clearSearch()
                else pane.setFilter('')
              }}
            >
              <Icon name="close" size={12} />
            </button>
          </Show>
        </label>

        <div class="seg" role="group" aria-label="View">
          <button classList={{ on: pane.view() === 'list' }} title="List (Ctrl+1)" onClick={() => (pane.setView('list'), setSettings('view', 'list'))}>
            <Icon name="list" size={15} />
          </button>
          <button classList={{ on: pane.view() === 'grid' }} title="Grid (Ctrl+2)" onClick={() => (pane.setView('grid'), setSettings('view', 'grid'))}>
            <Icon name="grid" size={15} />
          </button>
        </div>
      </header>

      <Show when={pane.search()}>
        <div class="search-note">
          <span>
            {pane.search()!.running ? 'Searching' : 'Searched'} inside <b>{trail()[trail().length - 1].label}</b> for "{pane.search()!.query}"
            <Show when={pane.search()!.capped}>, showing the first 20,000 matches</Show>
          </span>
          <Show when={pane.search()!.running}>
            <i class="pulse" />
          </Show>
          <button class="link" onClick={() => pane.clearSearch()}>
            Back to the folder
          </button>
        </div>
      </Show>

      <Show when={pane.path() !== HOME} fallback={<HomeView pane={pane} />}>
        <FileList pane={pane} />
      </Show>

      <footer class="status">
        <span class="count">{pane.path() === HOME ? plural(drives().length, 'drive') : status()}</span>
        <span class="grow" />
        <Show when={drive()}>
          <span class="free">
            {fmtSize(drive()!.free)} free on {drive()!.path.slice(0, 2)}
          </span>
        </Show>
        <button class="chip" classList={{ on: settings.folderSizes }} title="Measure folder sizes (Ctrl+Shift+S)" onClick={() => setSettings('folderSizes', !settings.folderSizes)}>
          <Icon name="sizes" size={13} /> <span>Folder sizes</span>
        </button>
        <button class="chip" classList={{ on: settings.showHidden }} title="Show hidden files (Ctrl+H)" onClick={() => setSettings('showHidden', !settings.showHidden)}>
          <Icon name="eye" size={13} /> <span>Hidden</span>
        </button>
      </footer>
    </section>
  )
}
