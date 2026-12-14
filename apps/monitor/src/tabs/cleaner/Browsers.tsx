import { invoke } from '@tauri-apps/api/core'
import { For, Show, createMemo, createResource, createSignal } from 'solid-js'
import { setSettings, settings, type BrowserPick } from '../../settings'
import { apps, fmtBytes } from '../../state'
import { AppIcon, Check, I, say, setConfirm } from '../../ui'

interface Found {
  id: string
  name: string
  exe: string
  path: string
  cache_bytes: number
  cookies: number | null
  history: number | null
  downloads: number | null
  has_history: boolean
}

interface Done {
  id: string
  name: string
  cache_bytes: number
  cookies: number
  history: number
  downloads: number
  problem: string | null
}

const NOTHING: BrowserPick = { cache: false, cookies: false, history: false, downloads: false }
const count = (n: number | null, one: string, many: string) => (n === null ? 'Locked while open' : n === 0 ? 'None' : `${n.toLocaleString()} ${n === 1 ? one : many}`)

export function Browsers() {
  const [found, { refetch }] = createResource(() => invoke<Found[]>('browsers'))
  const [cleaning, setCleaning] = createSignal(false)
  const [site, setSite] = createSignal('')

  const pick = (id: string) => settings.browsers[id] ?? NOTHING
  const set = (id: string, key: keyof BrowserPick, on: boolean) => setSettings('browsers', id, { ...pick(id), [key]: on })
  const running = (b: Found) => apps().find((a) => a.id === b.exe)
  const picked = createMemo(() => (found.latest ?? []).filter((b) => Object.values(pick(b.id)).some(Boolean)))
  /** Cookies and history are in files a running browser keeps locked. */
  const blocked = createMemo(() => picked().filter((b) => running(b) && (pick(b.id).cookies || pick(b.id).history || pick(b.id).downloads)))
  const cacheBytes = () => picked().reduce((n, b) => n + (pick(b.id).cache ? b.cache_bytes : 0), 0)
  const signsOut = () => picked().some((b) => pick(b.id).cookies)

  async function clean() {
    setCleaning(true)
    try {
      const done = await invoke<Done[]>('clean_browsers', {
        picks: picked().map((b) => ({ id: b.id, ...pick(b.id) })),
        keep: [...settings.keepSites],
      })
      const bytes = done.reduce((n, d) => n + d.cache_bytes, 0)
      const cookies = done.reduce((n, d) => n + d.cookies, 0)
      const entries = done.reduce((n, d) => n + d.history + d.downloads, 0)
      const parts = [bytes ? `${fmtBytes(bytes)} of cache` : '', cookies ? `${cookies.toLocaleString()} cookies` : '', entries ? `${entries.toLocaleString()} history entries` : ''].filter(Boolean)
      const problem = done.find((d) => d.problem)?.problem
      if (problem) say(parts.length ? `Removed ${parts.join(', ')}. ${problem}` : problem, true)
      else say(parts.length ? `Removed ${parts.join(', ')}.` : 'There was nothing to remove.')
    } catch (e) {
      say(`Couldn't clean the browsers: ${e}`, true)
    } finally {
      setCleaning(false)
      refetch()
    }
  }

  const ask = () =>
    setConfirm({
      title: `Clean ${picked().length === 1 ? picked()[0].name : `${picked().length} browsers`}?`,
      body: signsOut()
        ? `Removing cookies signs you out of every site${settings.keepSites.length ? ` except ${settings.keepSites.join(', ')}` : ''}. Bookmarks and saved passwords stay. None of this can be undone.`
        : 'Bookmarks, saved passwords and sign-ins stay. This can’t be undone.',
      action: 'Clean',
      danger: true,
      run: clean,
    })

  function addSite(raw: string) {
    const host = raw
      .trim()
      .toLowerCase()
      .replace(/^https?:\/\//, '')
      .replace(/^www\./, '')
      .split('/')[0]
    if (!host.includes('.')) return say('Type a site like github.com.', true)
    if (!settings.keepSites.includes(host)) setSettings('keepSites', (list) => [...list, host])
    setSite('')
  }

  return (
    <div class="page">
      <div class="page-main narrow">
        <section class="hero" style={{ '--c': 'var(--k-folder)' }}>
          <div class="hero-text">
            <h2>
              <Show when={found.latest} fallback="Looking">
                {picked().length ? fmtBytes(cacheBytes()) : 'Nothing ticked'}{' '}
                <span>{picked().length ? `of cache in ${picked().length === 1 ? picked()[0].name : `${picked().length} browsers`}` : ''}</span>
              </Show>
            </h2>
            <p>Tick what to remove in each browser. Bookmarks and saved passwords are never touched.</p>
          </div>
          <button class="btn primary" disabled={cleaning() || found.loading || !picked().length} onClick={ask}>
            {cleaning() ? 'Cleaning' : 'Clean'}
          </button>
        </section>

        <Show when={blocked().length}>
          <div class="banner">
            <I name="warn" size={16} />
            <span>
              Close{' '}
              {blocked()
                .map((b) => b.name)
                .join(' and ')}{' '}
              first. A running browser keeps its cookies and history locked, so only its cache would be cleaned.
            </span>
          </div>
        </Show>

        <Show when={found.latest && !found.latest.length}>
          <div class="empty inline">
            <h3>No browser found</h3>
            <p>ShiftEsc knows Chrome, Edge, Brave, Vivaldi, Opera, Opera GX and Firefox.</p>
          </div>
        </Show>

        <For each={found.latest}>
          {(b) => (
            <>
              <h3 class="section with-icon">
                <AppIcon path={b.path || (running(b)?.exe ?? '')} size={18} />
                {b.name}
                <Show when={running(b)}>
                  <em class="tag">Open</em>
                </Show>
              </h3>
              <div class="group">
                <label class="opt">
                  <Check on={pick(b.id).cache} set={(on) => set(b.id, 'cache', on)} label={`${b.name} cache`} />
                  <span class="opt-text">
                    <b>Cache</b>
                    <span>Copies of pages and images, kept to load sites faster. Sites load a little slower the next time.</span>
                  </span>
                  <b class="size">{b.cache_bytes ? fmtBytes(b.cache_bytes) : 'Nothing'}</b>
                </label>
                <label class="opt">
                  <Check on={pick(b.id).cookies} set={(on) => set(b.id, 'cookies', on)} label={`${b.name} cookies`} />
                  <span class="opt-text">
                    <b>Cookies</b>
                    <span>What keeps you signed in, and what trackers use to follow you. Removing them signs you out, except on the sites you keep below.</span>
                  </span>
                  <b class="size">{count(b.cookies, 'cookie', 'cookies')}</b>
                </label>
                <Show
                  when={b.has_history}
                  fallback={
                    <div class="opt off-note">
                      <span class="opt-text">
                        <span>
                          History and the download list of {b.name} are stored together with its bookmarks, so ShiftEsc leaves them alone. Clear them from {b.name}’s own settings.
                        </span>
                      </span>
                    </div>
                  }
                >
                  <label class="opt">
                    <Check on={pick(b.id).history} set={(on) => set(b.id, 'history', on)} label={`${b.name} history`} />
                    <span class="opt-text">
                      <b>History</b>
                      <span>The pages you visited and what you typed in the address bar.</span>
                    </span>
                    <b class="size">{count(b.history, 'page', 'pages')}</b>
                  </label>
                  <label class="opt">
                    <Check on={pick(b.id).downloads} set={(on) => set(b.id, 'downloads', on)} label={`${b.name} download list`} />
                    <span class="opt-text">
                      <b>Download list</b>
                      <span>Only the list. The downloaded files stay where they are.</span>
                    </span>
                    <b class="size">{count(b.downloads, 'entry', 'entries')}</b>
                  </label>
                </Show>
              </div>
            </>
          )}
        </For>

        <h3 class="section">Stay signed in to</h3>
        <div class="group">
          <form
            class="opt tall"
            onSubmit={(e) => {
              e.preventDefault()
              addSite(site())
            }}
          >
            <span class="opt-text">
              <span>Cookies of these sites survive a clean, in every browser.</span>
              <div class="chips">
                <For each={settings.keepSites} fallback={<span class="hint">None yet.</span>}>
                  {(host) => (
                    <span class="app-chip">
                      {host}
                      <button type="button" title={`Stop keeping ${host}`} onClick={() => setSettings('keepSites', (list) => list.filter((s) => s !== host))}>
                        <I name="close" size={11} />
                      </button>
                    </span>
                  )}
                </For>
              </div>
              <input class="field" placeholder="github.com" value={site()} onInput={(e) => setSite(e.currentTarget.value)} aria-label="Site to stay signed in to" />
            </span>
            <button class="btn small" disabled={!site().trim()}>
              Add
            </button>
          </form>
        </div>
      </div>
    </div>
  )
}
