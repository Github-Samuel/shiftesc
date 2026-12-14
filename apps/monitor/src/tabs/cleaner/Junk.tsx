import { invoke } from '@tauri-apps/api/core'
import { For, Show, createMemo, createResource, createSignal } from 'solid-js'
import { setSettings, settings } from '../../settings'
import { elevated, fmtBytes } from '../../state'
import { AdminBanner, Check, Choice, I, say, setConfirm } from '../../ui'

interface Item {
  name: string
  path: string
  bytes: number
}

interface Kind {
  id: string
  group: 'windows' | 'apps'
  admin: boolean
  /** The app or folder it belongs to exists on this PC. */
  present: boolean
  bytes: number
  files: number
  largest: Item[]
}

const TEXT: Record<string, { name: string; about: string }> = {
  temp: { name: 'Temporary files', about: 'Leftovers in your Temp folder that nothing has touched for a day.' },
  wintemp: { name: 'Windows temporary files', about: 'The system-wide Temp folder, older than a day.' },
  thumbs: { name: 'Thumbnail cache', about: 'Small previews of pictures and videos. Explorer draws them again when you next open a folder.' },
  crashes: { name: 'Crash dumps and error reports', about: 'Memory snapshots and reports saved when an app crashed.' },
  shaders: { name: 'Shader caches', about: 'Compiled graphics shaders. Games rebuild them, with some stutter the first time.' },
  logs: { name: 'Old Windows logs', about: 'Setup and servicing logs older than a week.' },
  updates: { name: 'Windows Update downloads', about: 'Installers of updates that are already applied.' },
  delivery: { name: 'Update sharing cache', about: 'Copies of updates Windows keeps to pass on to other PCs.' },
  recycle: { name: 'Recycle Bin', about: 'Deleted files you can still restore. Emptying it is final.' },
  discord: { name: 'Discord', about: 'Cached images and pages. Messages and settings stay.' },
  steam: { name: 'Steam', about: 'The store and community browser’s cache. Games and saves stay.' },
  spotify: { name: 'Spotify', about: 'Cached songs. Downloads for offline listening are fetched again.' },
  teams: { name: 'Teams', about: 'Cached images and pages. Chats and files stay.' },
  epic: { name: 'Epic Games Launcher', about: 'The launcher’s web cache. Games stay.' },
  vscode: { name: 'Visual Studio Code', about: 'Caches and old logs. Settings, extensions and open files stay.' },
  slack: { name: 'Slack', about: 'Cached images and pages. Messages stay.' },
}

const GROUPS = [
  { id: 'windows', name: 'Windows' },
  { id: 'apps', name: 'Apps' },
] as const

export function Junk() {
  const [found, { refetch }] = createResource(
    () => [...settings.junkKeep],
    (exclude) => invoke<Kind[]>('scan_junk', { exclude }),
  )
  const [opened, setOpened] = createSignal<string | null>(null)
  const [cleaning, setCleaning] = createSignal(false)
  const [folder, setFolder] = createSignal('')

  const kinds = createMemo(() => (found.latest ?? []).filter((k) => k.present && TEXT[k.id]))
  const ticked = createMemo(() => kinds().filter((k) => settings.junk[k.id]))
  const pickedBytes = () => ticked().reduce((n, k) => n + k.bytes, 0)
  const allBytes = () => kinds().reduce((n, k) => n + k.bytes, 0)
  const needsAdmin = () => !elevated() && ticked().some((k) => k.admin && k.bytes > 0)

  async function clean() {
    setCleaning(true)
    const asked = pickedBytes()
    try {
      const done = await invoke<Kind[]>('clean_junk', { ids: ticked().map((k) => k.id), exclude: [...settings.junkKeep] })
      const bytes = done.reduce((n, k) => n + k.bytes, 0)
      const short = asked - bytes > 50 * 1024 * 1024
      say(
        bytes ? `Deleted ${fmtBytes(bytes)}.${short ? ' The rest is in use or needs administrator rights.' : ''}` : 'Nothing could be deleted. The files are in use or need administrator rights.',
        !bytes,
      )
    } catch (e) {
      say(`Couldn't clean: ${e}`, true)
    } finally {
      setCleaning(false)
      refetch()
    }
  }

  const ask = () =>
    setConfirm({
      title: `Delete ${fmtBytes(pickedBytes())} for good?`,
      body: `${ticked()
        .filter((k) => k.bytes)
        .map((k) => TEXT[k.id].name)
        .join(', ')}. These files don't go to the Recycle Bin.`,
      action: 'Delete',
      danger: true,
      run: clean,
    })

  const keep = (path: string) => {
    const clean = path.trim().replace(/[\\/]+$/, '')
    if (!clean) return
    if (!settings.junkKeep.some((p) => p.toLowerCase() === clean.toLowerCase())) setSettings('junkKeep', (list) => [...list, clean])
    say(`${clean} will never be deleted.`)
  }

  return (
    <div class="page">
      <div class="page-main narrow">
        <section class="hero" style={{ '--c': 'var(--k-audio)' }}>
          <div class="hero-text">
            <h2>
              <Show when={found.latest} fallback="Measuring">
                {fmtBytes(pickedBytes())} <span>ticked, of {fmtBytes(allBytes())} found</span>
              </Show>
            </h2>
            <p>{found.loading ? 'Looking through the folders below. A full Temp folder takes a moment.' : 'Everything listed is rebuilt when needed or never read again. Tick what to delete.'}</p>
          </div>
          <button class="btn primary" disabled={cleaning() || found.loading || !pickedBytes()} onClick={ask}>
            {cleaning() ? 'Deleting' : 'Clean'}
          </button>
        </section>

        <Show when={needsAdmin()}>
          <AdminBanner>The ticked kinds marked Administrator are skipped until ShiftEsc runs as administrator.</AdminBanner>
        </Show>

        <For each={GROUPS}>
          {(group) => (
            <Show when={kinds().some((k) => k.group === group.id)}>
              <h3 class="section">{group.name}</h3>
              <div class="group">
                <For each={kinds().filter((k) => k.group === group.id)}>
                  {(kind) => (
                    <>
                      <div class="opt" classList={{ nothing: !kind.bytes }}>
                        <Check on={!!settings.junk[kind.id]} set={(on) => setSettings('junk', kind.id, on)} label={TEXT[kind.id].name} />
                        <span class="opt-text">
                          <b>{TEXT[kind.id].name}</b>
                          <span>{TEXT[kind.id].about}</span>
                        </span>
                        <Show when={kind.admin}>
                          <em class="tag" classList={{ ok: elevated() }}>
                            Administrator
                          </em>
                        </Show>
                        <Show when={kind.largest.length}>
                          <button class="mini" onClick={() => setOpened(opened() === kind.id ? null : kind.id)}>
                            {opened() === kind.id ? 'Hide' : 'What is it'}
                          </button>
                        </Show>
                        <b class="size">{kind.bytes ? fmtBytes(kind.bytes) : 'Nothing'}</b>
                      </div>
                      <Show when={opened() === kind.id}>
                        <ul class="largest">
                          <For each={kind.largest}>
                            {(item) => (
                              <li>
                                <span title={item.path}>{item.name}</span>
                                <span class="track">
                                  <i style={{ transform: `scaleX(${item.bytes / (kind.largest[0]?.bytes || 1)})` }} />
                                </span>
                                <b>{fmtBytes(item.bytes)}</b>
                                <button class="mini" title={`Never delete ${item.path}`} onClick={() => keep(item.path)}>
                                  Never delete
                                </button>
                              </li>
                            )}
                          </For>
                        </ul>
                      </Show>
                    </>
                  )}
                </For>
              </div>
            </Show>
          )}
        </For>

        <div class="row-end">
          <button class="link" onClick={() => kinds().forEach((k) => setSettings('junk', k.id, !k.admin || elevated()))}>
            Tick all
          </button>
          <button class="link" onClick={() => kinds().forEach((k) => setSettings('junk', k.id, false))}>
            Tick none
          </button>
          <button class="link" disabled={found.loading} onClick={() => refetch()}>
            Measure again
          </button>
        </div>

        <h3 class="section">Never delete</h3>
        <div class="group">
          <For each={settings.junkKeep}>
            {(path) => (
              <div class="opt slim">
                <span class="opt-text">
                  <b class="path">{path}</b>
                </span>
                <button class="tool" title="Let the cleaner delete it again" onClick={() => setSettings('junkKeep', (list) => list.filter((p) => p !== path))}>
                  <I name="close" size={14} />
                </button>
              </div>
            )}
          </For>
          <form
            class="opt"
            onSubmit={(e) => {
              e.preventDefault()
              keep(folder())
              setFolder('')
            }}
          >
            <span class="opt-text">
              <span>Folders the cleaner skips, with everything inside. Press “What is it” on a kind above to add one from its list, or type a folder here.</span>
              <input class="field" placeholder="C:\Folder\To keep" value={folder()} onInput={(e) => setFolder(e.currentTarget.value)} aria-label="Folder to never delete" />
            </span>
            <button class="btn small" disabled={!folder().trim()}>
              Add
            </button>
          </form>
        </div>

        <h3 class="section">Clean by itself</h3>
        <div class="group">
          <div class="opt">
            <span class="opt-text">
              <b>Delete the ticked kinds without asking</b>
              <span>Runs while ShiftEsc is open or in the tray, and tells you what it freed.</span>
            </span>
            <Choice
              label="When to clean by itself"
              value={settings.junkSchedule.mode}
              options={
                [
                  ['off', 'Never'],
                  ['weekly', 'Every week'],
                  ['low', 'When space runs low'],
                ] as const
              }
              set={(mode) => setSettings('junkSchedule', 'mode', mode)}
            />
          </div>
          <Show when={settings.junkSchedule.mode === 'low'}>
            <div class="opt">
              <span class="opt-text">
                <b class="sentence">
                  When the Windows drive has under
                  <input
                    type="number"
                    min="1"
                    max="500"
                    value={settings.junkSchedule.freeGb}
                    aria-label="Free space in gigabytes that starts a clean"
                    onChange={(e) => setSettings('junkSchedule', 'freeGb', Math.max(1, Math.min(500, Number(e.currentTarget.value) || 20)))}
                  />
                  GB free
                </b>
                <span>At most once a day.</span>
              </span>
            </div>
          </Show>
        </div>

        <h3 class="section">Left to Windows</h3>
        <div class="group">
          <div class="opt">
            <span class="opt-text">
              <b>Old Windows installations and update backups</b>
              <span>These can be several gigabytes, but removing them by hand can break rolling an update back. Windows’ own clean-up does it safely.</span>
            </span>
            <button class="btn small" onClick={() => invoke('open_storage_settings')}>
              Open Windows’ clean-up
            </button>
          </div>
        </div>
      </div>
    </div>
  )
}
