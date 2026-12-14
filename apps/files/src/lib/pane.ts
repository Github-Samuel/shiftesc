import { batch, createMemo, createRoot, createSignal } from 'solid-js'
import { cleanError } from './format'
import { ipc, type Entry, type Hit } from './ipc'
import { extOf, kindOf, type Kind } from './kinds'
import { HOME, join, norm, parent, samePath } from './paths'
import { settings } from './settings'

export interface Item {
  name: string
  lower: string
  path: string
  /** Folder the item sits in. Differs from the pane's path in search results. */
  where: string
  dir: boolean
  size: number
  modified: number
  created: number
  attrs: number
  ext: string
  kind: Kind
}

export type SortKey = 'name' | 'modified' | 'kind' | 'size'
export type View = 'list' | 'grid'

const HIDDEN = 0x2
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

function toItem(e: Entry, where: string): Item {
  const ext = e.dir ? '' : extOf(e.name)
  return {
    name: e.name,
    lower: e.name.toLowerCase(),
    path: join(where, e.name),
    where,
    dir: e.dir,
    size: e.size,
    modified: e.modified,
    created: e.created,
    attrs: e.attrs,
    ext,
    kind: kindOf(ext, e.dir),
  }
}

let seq = 0

export function createPane(start: string) {
  return createRoot((dispose) => {
    const id = `p${++seq}`
    const [path, setPath] = createSignal(norm(start))
    const [items, setItems] = createSignal<Item[]>([])
    const [loading, setLoading] = createSignal(false)
    const [error, setError] = createSignal<string | null>(null)
    const [selection, setSelection] = createSignal<Set<string>>(new Set(), { equals: false })
    const [cursor, setCursor] = createSignal<string | null>(null)
    const [sort, setSort] = createSignal<{ key: SortKey; dir: 1 | -1 }>({ key: 'name', dir: 1 })
    const [view, setView] = createSignal<View>(settings.view)
    const [filter, setFilter] = createSignal('')
    const [sizes, setSizes] = createSignal<Map<string, number>>(new Map(), { equals: false })
    const [search, setSearch] = createSignal<{ query: string; running: boolean; capped: boolean } | null>(null)
    const [renaming, setRenaming] = createSignal<string | null>(null)
    const [histV, setHistV] = createSignal(0)

    let hist: string[] = [path()]
    let hIndex = 0
    let anchor: string | null = null
    let loadSeq = 0
    let jobSeq = 0
    let sizesJob = ''
    let searchJob = ''

    const sizeOf = (it: Item): number | undefined => (it.dir ? sizes().get(it.path) : it.size)

    const rows = createMemo(() => {
      const f = search() ? '' : filter().trim().toLowerCase()
      const showHidden = settings.showHidden
      const list = items().filter((it) => (showHidden || !(it.attrs & HIDDEN)) && (!f || it.lower.includes(f)))
      const { key, dir } = sort()
      const known = key === 'size' ? sizes() : null
      const size = (it: Item) => (it.dir ? (known!.get(it.path) ?? -1) : it.size)
      list.sort((a, b) => {
        if (a.dir !== b.dir) return a.dir ? -1 : 1
        let c = 0
        if (key === 'modified') c = a.modified - b.modified
        else if (key === 'size') c = size(a) - size(b)
        else if (key === 'kind') c = a.kind.localeCompare(b.kind) || a.ext.localeCompare(b.ext)
        return (c || collator.compare(a.name, b.name)) * dir
      })
      return list
    })

    const maxSize = createMemo(() => {
      let max = 0
      const known = sizes()
      for (const it of rows()) {
        const s = it.dir ? (known.get(it.path) ?? 0) : it.size
        if (s > max) max = s
      }
      return max
    })

    const selected = createMemo(() => {
      const sel = selection()
      return sel.size ? rows().filter((it) => sel.has(it.path)) : []
    })

    function startSizes(onlyMissing: boolean) {
      if (sizesJob) ipc.cancelJob(sizesJob)
      sizesJob = ''
      if (!settings.folderSizes || search() || path() === HOME) return
      const known = sizes()
      const dirs = items()
        .filter((it) => it.dir && !(it.attrs & 0x400) && !(onlyMissing && known.has(it.path)))
        .map((it) => it.path)
      if (!dirs.length) return
      sizesJob = `sizes:${id}:${++jobSeq}`
      ipc.folderSizes(sizesJob, dirs)
    }

    let pendingSizes: [string, number][] = []
    let sizeFlush = 0
    function addSize(job: string, p: string, size: number) {
      if (job !== sizesJob) return
      pendingSizes.push([p, size])
      if (sizeFlush) return
      sizeFlush = window.setTimeout(() => {
        sizeFlush = 0
        const batchOf = pendingSizes
        pendingSizes = []
        setSizes((m) => {
          for (const [k, v] of batchOf) m.set(k, v)
          return m
        })
      }, 120)
    }

    async function load(keep = false) {
      const p = path()
      const mine = ++loadSeq
      if (p === HOME) {
        batch(() => {
          setItems([])
          setError(null)
          setLoading(false)
        })
        return
      }
      if (!keep) setLoading(true)
      try {
        const entries = await ipc.listDir(p)
        if (mine !== loadSeq) return
        const list = entries.map((e) => toItem(e, p))
        batch(() => {
          setItems(list)
          setError(null)
          setLoading(false)
          if (keep && selection().size) {
            const alive = new Set(list.map((it) => it.path))
            setSelection((sel) => {
              for (const s of sel) if (!alive.has(s)) sel.delete(s)
              return sel
            })
          }
        })
        startSizes(keep)
      } catch (e) {
        if (mine !== loadSeq) return
        batch(() => {
          setItems([])
          setError(cleanError(e))
          setLoading(false)
        })
      }
    }

    function stopJobs() {
      if (sizesJob) ipc.cancelJob(sizesJob)
      if (searchJob) ipc.cancelJob(searchJob)
      sizesJob = searchJob = ''
    }

    async function navigate(to: string, o: { push?: boolean; select?: string } = {}) {
      to = norm(to)
      stopJobs()
      batch(() => {
        if (o.push !== false && !samePath(to, path())) {
          hist = hist.slice(0, hIndex + 1)
          hist.push(to)
          hIndex = hist.length - 1
        }
        setHistV((v) => v + 1)
        setPath(to)
        setFilter('')
        setSearch(null)
        setSelection(new Set<string>())
        setCursor(null)
        setSizes(new Map())
        setRenaming(null)
        setItems([])
      })
      anchor = null
      await load()
      if (o.select) focusItem(o.select)
    }

    /** Select one item by path and scroll it into view. */
    function focusItem(p: string) {
      const index = rows().findIndex((it) => samePath(it.path, p))
      if (index < 0) return
      selectOnly(rows()[index].path)
      api.reveal(index)
    }

    function go(delta: number) {
      const next = hIndex + delta
      if (next < 0 || next >= hist.length) return
      const from = path()
      hIndex = next
      navigate(hist[next], { push: false, select: delta < 0 ? from : undefined })
    }

    function up() {
      const from = path()
      if (from !== HOME) navigate(parent(from), { select: from })
    }

    function selectOnly(p: string) {
      anchor = p
      batch(() => {
        setSelection(new Set([p]))
        setCursor(p)
      })
    }

    function toggle(p: string) {
      anchor = p
      batch(() => {
        setSelection((sel) => {
          if (!sel.delete(p)) sel.add(p)
          return sel
        })
        setCursor(p)
      })
    }

    function rangeTo(p: string) {
      const list = rows()
      const a = Math.max(0, list.findIndex((it) => it.path === (anchor ?? p)))
      const b = list.findIndex((it) => it.path === p)
      if (b < 0) return
      const [lo, hi] = a < b ? [a, b] : [b, a]
      batch(() => {
        setSelection(new Set(list.slice(lo, hi + 1).map((it) => it.path)))
        setCursor(p)
      })
    }

    function selectAll() {
      setSelection(new Set(rows().map((it) => it.path)))
    }

    function clearSelection() {
      anchor = null
      setSelection(new Set<string>())
    }

    function moveCursor(delta: number, extend: boolean) {
      const list = rows()
      if (!list.length) return
      const current = list.findIndex((it) => it.path === cursor())
      const next = Math.min(list.length - 1, Math.max(0, current < 0 ? (delta > 0 ? 0 : list.length - 1) : current + delta))
      if (extend) rangeTo(list[next].path)
      else selectOnly(list[next].path)
      api.reveal(next)
    }

    function runSearch(query: string) {
      if (!query.trim() || path() === HOME) return
      stopJobs()
      searchJob = `search:${id}:${++jobSeq}`
      ++loadSeq
      batch(() => {
        setSearch({ query, running: true, capped: false })
        setItems([])
        setSelection(new Set<string>())
        setCursor(null)
        setLoading(false)
        setError(null)
      })
      ipc.search(searchJob, path(), query, settings.showHidden)
    }

    function addHits(job: string, hits: Hit[], done: boolean) {
      if (job !== searchJob) return
      batch(() => {
        if (hits.length) setItems((prev) => prev.concat(hits.map((h) => toItem(h, h.dir_path))))
        if (done) setSearch((s) => s && { ...s, running: false, capped: items().length >= 20_000 })
      })
    }

    function clearSearch() {
      if (!search()) return
      stopJobs()
      batch(() => {
        setSearch(null)
        setFilter('')
        setItems([])
      })
      load()
    }

    function toggleSort(key: SortKey) {
      setSort((s) => (s.key === key ? { key, dir: s.dir === 1 ? -1 : 1 } : { key, dir: key === 'name' || key === 'kind' ? 1 : -1 }))
    }

    const api = {
      id,
      path,
      items,
      rows,
      loading,
      error,
      selection,
      selected,
      cursor,
      setCursor,
      sort,
      toggleSort,
      view,
      setView,
      filter,
      setFilter,
      sizes,
      sizeOf,
      maxSize,
      search,
      renaming,
      setRenaming,
      canBack: () => (histV(), hIndex > 0),
      canForward: () => (histV(), hIndex < hist.length - 1),
      navigate,
      reload: (keep = true) => (search() ? Promise.resolve() : load(keep)),
      refresh: () => {
        setSizes(new Map())
        return search() ? Promise.resolve() : load(false)
      },
      back: () => go(-1),
      forward: () => go(1),
      up,
      selectOnly,
      toggle,
      rangeTo,
      selectAll,
      clearSelection,
      moveCursor,
      focusItem,
      runSearch,
      addHits,
      clearSearch,
      addSize,
      restartSizes: () => startSizes(false),
      /** Set by the list view: scroll a row index into view. */
      reveal: (_index: number) => {},
      /** Set by the list view: items per row (1 in list view). */
      cols: 1,
      /** Set by the list view: rows per page. */
      pageRows: 10,
      dispose: () => {
        stopJobs()
        dispose()
      },
    }
    return api
  })
}

export type Pane = ReturnType<typeof createPane>
