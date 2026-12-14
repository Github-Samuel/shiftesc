import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { For, Show, createMemo, createResource, createSignal, onCleanup, onMount } from 'solid-js'
import { fmtBytes } from '../../state'
import { Check, Choice, I, openMenu, say, setConfirm } from '../../ui'

interface Drive {
  mount: string
  name: string
  total: number
  free: number
}

interface Child {
  name: string
  path: string
  bytes: number
  files: number
  dir: boolean
}

interface Measured {
  path: string
  bytes: number
  files: number
  denied: number
  children: Child[]
  largest: [string, number][]
}

interface Copies {
  bytes: number
  paths: string[]
}

interface Progress {
  files: number
  bytes: number
  step: 'measuring' | 'comparing'
}

const MB = 1024 * 1024
const fileName = (path: string) => path.split('\\').pop() ?? path
const folderOf = (path: string) => path.slice(0, Math.max(3, path.lastIndexOf('\\')))

export function Space() {
  const [drives] = createResource(() => invoke<Drive[]>('disks'))
  const [path, setPath] = createSignal<string | null>(null)
  const [measured, setMeasured] = createSignal<Measured | null>(null)
  const [busy, setBusy] = createSignal<'measuring' | 'duplicates' | null>(null)
  const [progress, setProgress] = createSignal<Progress | null>(null)
  const [copies, setCopies] = createSignal<Copies[] | null>(null)
  const [ticked, setTicked] = createSignal<Set<string>>(new Set(), { equals: false })
  const [minSize, setMinSize] = createSignal(10)
  const [typed, setTyped] = createSignal('')

  onMount(() => {
    const off = listen<Progress>('scan-progress', (e) => setProgress(e.payload))
    onCleanup(() => {
      off.then((stop) => stop())
      invoke('stop_search')
    })
  })

  async function open(next: string) {
    setPath(next)
    setMeasured(null)
    setCopies(null)
    setProgress(null)
    setBusy('measuring')
    try {
      const result = await invoke<Measured>('measure_folder', { path: next })
      // A newer search may have replaced this one while it ran.
      if (path() === next) setMeasured(result)
    } catch (e) {
      if (e !== 'stopped') say(String(e), true)
    } finally {
      if (path() === next) setBusy(null)
    }
  }

  function home() {
    invoke('stop_search')
    setPath(null)
    setMeasured(null)
    setCopies(null)
    setBusy(null)
  }

  async function findCopies() {
    const here = path()
    if (!here) return
    setCopies(null)
    setTicked(new Set<string>())
    setProgress(null)
    setBusy('duplicates')
    try {
      const found = await invoke<Copies[]>('find_duplicates', { path: here, minBytes: minSize() * MB })
      if (path() === here) setCopies(found)
    } catch (e) {
      if (e !== 'stopped') say(String(e), true)
    } finally {
      if (path() === here) setBusy(null)
    }
  }

  const crumbs = createMemo(() => {
    const here = path()
    if (!here) return []
    const parts = here.split('\\').filter(Boolean)
    return parts.map((part, i) => ({ name: part, path: i === 0 ? `${part}\\` : parts.slice(0, i + 1).join('\\') }))
  })
  const biggest = () => Math.max(1, measured()?.children[0]?.bytes ?? 1)

  async function bin(paths: string[], what: string) {
    try {
      const gone = await invoke<number>('recycle', { paths })
      say(gone ? `Moved ${what} to the Recycle Bin.` : `${what} couldn't be moved. It is probably in use.`, !gone)
      return gone
    } catch (e) {
      say(String(e), true)
      return 0
    }
  }

  const askBin = (target: { path: string; name: string; bytes: number }) =>
    setConfirm({
      title: `Move ${target.name} to the Recycle Bin?`,
      body: `${fmtBytes(target.bytes)} at ${target.path}. You can restore it from the Recycle Bin until that is emptied.`,
      action: 'Move to Recycle Bin',
      danger: true,
      run: async () => {
        if ((await bin([target.path], target.name)) && path()) open(path()!)
      },
    })

  const itemMenu = (e: MouseEvent, target: { path: string; name: string; bytes: number }) =>
    openMenu(e, [
      { label: 'Show in Explorer', run: () => void invoke('reveal', { path: target.path }) },
      { label: 'Copy path', run: () => void navigator.clipboard.writeText(target.path).then(() => say('Path copied.')) },
      {},
      { label: 'Move to Recycle Bin', danger: true, run: () => askBin(target) },
    ])

  // ---- Copies -------------------------------------------------------------------------

  const wasted = () => (copies() ?? []).reduce((n, c) => n + c.bytes * (c.paths.length - 1), 0)
  const tickedBytes = () => (copies() ?? []).reduce((n, c) => n + c.bytes * c.paths.filter((p) => ticked().has(p)).length, 0)
  /** The last copy left in a set can't be ticked: one always stays. */
  const isLast = (set: Copies, p: string) => !ticked().has(p) && set.paths.filter((x) => !ticked().has(x)).length === 1

  function tick(p: string, on: boolean) {
    setTicked((all) => {
      if (on) all.add(p)
      else all.delete(p)
      return all
    })
  }

  const tickExtras = () => setTicked(new Set((copies() ?? []).flatMap((c) => c.paths.slice(1))))

  const askBinCopies = () =>
    setConfirm({
      title: `Move ${ticked().size} ${ticked().size === 1 ? 'copy' : 'copies'} to the Recycle Bin?`,
      body: `That frees ${fmtBytes(tickedBytes())} once the Recycle Bin is emptied. One copy of every file stays where it is.`,
      action: 'Move to Recycle Bin',
      danger: true,
      run: async () => {
        const gone = await bin([...ticked()], `${ticked().size} ${ticked().size === 1 ? 'copy' : 'copies'}`)
        if (gone) findCopies()
      },
    })

  return (
    <div class="page">
      <Show
        when={path()}
        fallback={
          <div class="page-main narrow">
            <section class="hero" style={{ '--c': 'var(--k-audio)' }}>
              <div class="hero-text">
                <h2>What is filling your drives</h2>
                <p>Pick a drive to see its folders by size, its largest files, and files that are stored more than once.</p>
              </div>
            </section>
            <h3 class="section">Drives</h3>
            <div class="group">
              <For each={drives()}>
                {(d) => (
                  <button class="opt drive-pick" onClick={() => open(d.mount)}>
                    <span class="opt-text">
                      <b>
                        {d.mount.replace(/\\$/, '')} {d.name}
                      </b>
                      <span>
                        {fmtBytes(d.total - d.free)} used of {fmtBytes(d.total)}, {fmtBytes(d.free)} free
                      </span>
                    </span>
                    <span class="track wide" classList={{ full: d.free / d.total < 0.1 }}>
                      <i style={{ transform: `scaleX(${(d.total - d.free) / Math.max(1, d.total)})` }} />
                    </span>
                    <I name="chevron" size={15} />
                  </button>
                )}
              </For>
              <form
                class="opt"
                onSubmit={(e) => {
                  e.preventDefault()
                  if (typed().trim())
                    open(
                      typed()
                        .trim()
                        .replace(/[\\/]+/g, '\\')
                        .replace(/[\\/]+$/, '')
                        .replace(/^([a-z]:)$/i, '$1\\'),
                    )
                }}
              >
                <span class="opt-text">
                  <span>Or look at one folder only, which is much quicker than a whole drive.</span>
                  <input class="field" placeholder="C:\Users" value={typed()} onInput={(e) => setTyped(e.currentTarget.value)} spellcheck={false} aria-label="Folder to measure" />
                </span>
                <button class="btn small" disabled={!typed().trim()}>
                  Measure
                </button>
              </form>
            </div>
          </div>
        }
      >
        <div class="page-main">
          <header class="crumbs">
            <button class="tool" title="Back to the drives" onClick={home}>
              <I name="chevron" size={15} class="flip" />
            </button>
            <For each={crumbs()}>
              {(c, i) => (
                <>
                  <Show when={i() > 0}>
                    <I name="chevron" size={12} />
                  </Show>
                  <button classList={{ here: i() === crumbs().length - 1 }} onClick={() => open(c.path)}>
                    {c.name}
                  </button>
                </>
              )}
            </For>
            <span class="grow" />
            <Show
              when={busy()}
              fallback={
                <span class="crumb-tools">
                  <Choice
                    label="Smallest file to compare"
                    value={minSize()}
                    options={
                      [
                        [1, '1 MB+'],
                        [10, '10 MB+'],
                        [100, '100 MB+'],
                      ] as const
                    }
                    set={setMinSize}
                  />
                  <button class="btn small" onClick={findCopies}>
                    Find copies
                  </button>
                </span>
              }
            >
              <button
                class="btn small"
                onClick={() => {
                  invoke('stop_search')
                  setBusy(null)
                }}
              >
                Stop
              </button>
            </Show>
          </header>

          <Show when={busy()}>
            <div class="working">
              <span class="spinner" />
              <b>{busy() === 'measuring' ? 'Measuring' : progress()?.step === 'comparing' ? 'Comparing files that look alike' : 'Listing files'}</b>
              <span>
                <Show when={progress()} fallback="Starting">
                  {progress()!.step === 'comparing' ? `${fmtBytes(progress()!.bytes)} read` : `${progress()!.files.toLocaleString()} files, ${fmtBytes(progress()!.bytes)}`}
                </Show>
              </span>
            </div>
          </Show>

          <Show when={copies()}>
            <section class="found">
              <header class="side-head">
                <div>
                  <h3>{copies()!.length ? `${copies()!.length} files are stored more than once` : 'No copies found'}</h3>
                  <p>
                    {copies()!.length
                      ? `The extra copies take ${fmtBytes(wasted())}. Tick the ones to remove; one of each always stays.`
                      : `Nothing of ${minSize()} MB or more in this folder exists twice.`}
                  </p>
                </div>
                <Show when={copies()!.length}>
                  <button class="link" onClick={tickExtras}>
                    Tick all but the first
                  </button>
                  <button class="btn danger small" disabled={!ticked().size} onClick={askBinCopies}>
                    {ticked().size ? `Recycle ${ticked().size} (${fmtBytes(tickedBytes())})` : 'Recycle'}
                  </button>
                </Show>
                <button class="tool" title="Back to the folders" onClick={() => setCopies(null)}>
                  <I name="close" size={14} />
                </button>
              </header>
              <For each={copies()}>
                {(set) => (
                  <div class="copies">
                    <h4>
                      {fileName(set.paths[0])}{' '}
                      <span>
                        {set.paths.length} copies of {fmtBytes(set.bytes)}
                      </span>
                    </h4>
                    <For each={set.paths}>
                      {(p) => (
                        <label class="copy" classList={{ locked: isLast(set, p) }} onContextMenu={(e) => itemMenu(e, { path: p, name: fileName(p), bytes: set.bytes })}>
                          <Check on={ticked().has(p)} set={(on) => !isLast(set, p) && tick(p, on)} label={`Remove ${p}`} />
                          <span title={p}>{folderOf(p)}</span>
                          <Show when={isLast(set, p)}>
                            <em class="tag ok">Stays</em>
                          </Show>
                        </label>
                      )}
                    </For>
                  </div>
                )}
              </For>
            </section>
          </Show>

          <Show when={measured() && !copies()}>
            <p class="summary">
              <b>{fmtBytes(measured()!.bytes)}</b> in {measured()!.files.toLocaleString()} files.
              <Show when={measured()!.denied}> {measured()!.denied.toLocaleString()} folders couldn’t be read without administrator rights, so the real figure is higher.</Show>
            </p>
            <div class="sizes">
              <For each={measured()!.children.slice(0, 200)}>
                {(c) => (
                  <div class="size-row" classList={{ dir: c.dir }} onClick={() => c.dir && open(c.path)} onContextMenu={(e) => itemMenu(e, c)} title={c.dir ? `Open ${c.name}` : c.path}>
                    <I name={c.dir ? 'folder' : 'file'} size={15} />
                    <span class="name">{c.name}</span>
                    <span class="track wide">
                      <i style={{ transform: `scaleX(${c.bytes / biggest()})` }} />
                    </span>
                    <span class="count">{c.dir ? `${c.files.toLocaleString()} files` : ''}</span>
                    <b>{fmtBytes(c.bytes)}</b>
                  </div>
                )}
              </For>
              <Show when={!measured()!.children.length}>
                <div class="empty inline">
                  <h3>This folder is empty</h3>
                </div>
              </Show>
            </div>
          </Show>
        </div>

        <Show when={measured() && !copies()}>
          <aside class="page-side wide">
            <header class="side-head">
              <div>
                <h3>Largest files</h3>
                <p>Anywhere inside {crumbs().at(-1)?.name}. Right-click one for more.</p>
              </div>
            </header>
            <div class="side-list">
              <For each={measured()!.largest} fallback={<p class="hint pad">No file here is over 1 MB.</p>}>
                {([p, bytes]) => (
                  <div class="big-file" onContextMenu={(e) => itemMenu(e, { path: p, name: fileName(p), bytes })}>
                    <span class="two">
                      <b title={p}>{fileName(p)}</b>
                      <i title={folderOf(p)}>{folderOf(p)}</i>
                    </span>
                    <b class="size">{fmtBytes(bytes)}</b>
                    <button class="mini" title="Show in Explorer" onClick={() => invoke('reveal', { path: p })}>
                      Show
                    </button>
                  </div>
                )}
              </For>
            </div>
          </aside>
        </Show>
      </Show>
    </div>
  )
}
