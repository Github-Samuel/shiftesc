import { For, Index, Show, createMemo } from 'solid-js'
import { setSettings, settings, type PlanOptions } from '../../settings'
import { appName, apps, elevated, fmtBytes, fmtPct, sample } from '../../state'
import { AdminBanner, AppIcon, Check, Choice, MemoryBar, Switch, freeMemory, freeing, lastClean } from '../../ui'

const KINDS: { id: keyof PlanOptions; name: string; about: string; admin: boolean }[] = [
  { id: 'apps', name: 'Memory apps hold but aren’t using', about: 'Each app gives back what it isn’t touching right now, and takes it back when it needs it.', admin: false },
  { id: 'fileCache', name: 'Windows’ file cache', about: 'Recently read files Windows keeps in memory. Opening them again is slower the first time.', admin: true },
  { id: 'modified', name: 'Changes waiting to be saved', about: 'Writes changed memory out to the page file so it can be reused.', admin: true },
  { id: 'standbyLow', name: 'Standby memory, least useful part', about: 'Cached data Windows rates as least likely to be needed again.', admin: true },
  { id: 'standby', name: 'All standby memory', about: 'Everything Windows cached in case it is needed. Frees the most, and apps reload it from disk.', admin: true },
]

const stepNames: Record<string, string> = {
  apps: 'Apps',
  fileCache: 'File cache',
  modified: 'Waiting changes',
  standbyLow: 'Standby, least useful',
  standby: 'Standby',
}

const ago = (at: number) => {
  const m = Math.floor((Date.now() - at) / 60_000)
  return m < 1 ? 'just now' : m === 1 ? 'a minute ago' : m < 60 ? `${m} minutes ago` : 'over an hour ago'
}

export function Memory() {
  const s = () => sample()
  const memPct = () => (s() ? (s()!.mem_used / s()!.mem_total) * 100 : 0)
  const byMemory = createMemo(() => [...apps()].sort((a, b) => b.mem - a.mem).slice(0, 80))
  const maxMem = () => Math.max(1, byMemory()[0]?.mem ?? 1)
  const included = (id: string) => !settings.exclude.includes(id)
  const include = (id: string, on: boolean) => setSettings('exclude', (list) => (on ? list.filter((x) => x !== id) : [...list, id]))
  const wantsAdmin = () => KINDS.some((k) => k.admin && settings.plan[k.id])
  return (
    <div class="page cleaner">
      <div class="page-main">
        <section class="hero" style={{ '--c': 'var(--k-video)' }}>
          <div class="hero-text">
            <h2>
              {fmtBytes(s()?.mem_used ?? 0)} <span>in use of {fmtBytes(s()?.mem_total ?? 0)}</span>
            </h2>
            <p>
              {fmtBytes(s()?.mem_available ?? 0)} available.{' '}
              <Show when={lastClean()} fallback="Nothing freed yet this session.">
                {(c) => (
                  <>
                    {c().auto ? 'Freed automatically' : 'Freed'} {fmtBytes(c().result.freed)} {ago(c().at)}.
                  </>
                )}
              </Show>
            </p>
          </div>
          <button class="btn primary" disabled={freeing()} onClick={() => freeMemory()}>
            {freeing() ? 'Freeing' : 'Free up memory'}
          </button>
          <MemoryBar />
        </section>

        <Show when={lastClean()?.result.steps.length}>
          <ul class="steps">
            <For each={lastClean()!.result.steps}>
              {(step) => (
                <li classList={{ failed: !step.ok }}>
                  <b>{stepNames[step.id] ?? step.id}</b>
                  {step.ok ? step.note || 'done' : step.note || 'nothing to trim'}
                </li>
              )}
            </For>
          </ul>
        </Show>

        <h3 class="section">What to free</h3>
        <Show when={wantsAdmin()}>
          <AdminBanner>The ticked items marked Administrator are skipped until ShiftEsc runs as administrator.</AdminBanner>
        </Show>
        <div class="group">
          <For each={KINDS}>
            {(kind) => (
              <label class="opt">
                <Check on={settings.plan[kind.id]} set={(on) => setSettings('plan', kind.id, on)} label={kind.name} />
                <span class="opt-text">
                  <b>{kind.name}</b>
                  <span>{kind.about}</span>
                </span>
                <Show when={kind.admin}>
                  <em class="tag" classList={{ ok: elevated() }}>
                    Administrator
                  </em>
                </Show>
              </label>
            )}
          </For>
        </div>

        <h3 class="section">Automatically</h3>
        <div class="group">
          <div class="opt">
            <span class="opt-text">
              <b>Free memory when it runs high</b>
              <span>Runs the same choices as above while ShiftEsc is open, minimized or in the tray.</span>
            </span>
            <Switch on={settings.auto.enabled} set={(on) => setSettings('auto', 'enabled', on)} label="Free memory automatically" />
          </div>
          <div class="opt" classList={{ off: !settings.auto.enabled }}>
            <span class="opt-text">
              <b>When memory in use reaches {settings.auto.threshold}%</b>
              <span>It is at {fmtPct(memPct())} now.</span>
            </span>
            <input
              type="range"
              min="50"
              max="95"
              step="5"
              value={settings.auto.threshold}
              aria-label="Memory percentage that starts a clean"
              onInput={(e) => setSettings('auto', 'threshold', Number(e.currentTarget.value))}
            />
          </div>
          <div class="opt" classList={{ off: !settings.auto.enabled }}>
            <span class="opt-text">
              <b>No more often than</b>
              <span>Cleaning again straight away frees little and makes apps stutter.</span>
            </span>
            <Choice
              label="Shortest gap between automatic cleans"
              value={settings.auto.cooldownMinutes}
              options={
                [
                  [1, '1 min'],
                  [5, '5 min'],
                  [15, '15 min'],
                  [30, '30 min'],
                ] as const
              }
              set={(v) => setSettings('auto', 'cooldownMinutes', v)}
            />
          </div>
        </div>
      </div>

      <aside class="page-side">
        <header class="side-head">
          <div>
            <h3>Apps to trim</h3>
            <p>Untick anything that should keep its memory, such as a game.</p>
          </div>
          <Show when={settings.exclude.length}>
            <button class="link" onClick={() => setSettings('exclude', [])}>
              Tick all
            </button>
          </Show>
        </header>
        <div class="side-list" classList={{ off: !settings.plan.apps }}>
          <Index each={byMemory()}>
            {(app) => (
              <div class="pick-app">
                <Check on={included(app().id)} set={(on) => include(app().id, on)} label={appName(app().name)} />
                <AppIcon path={app().exe} />
                <span class="name">{appName(app().name)}</span>
                <span class="track">
                  <i style={{ transform: `scaleX(${app().mem / maxMem()})` }} />
                </span>
                <b>{fmtBytes(app().mem)}</b>
                <button class="mini" title={`Free ${appName(app().name)}'s memory now`} disabled={freeing()} onClick={() => freeMemory(app())}>
                  Free
                </button>
              </div>
            )}
          </Index>
        </div>
      </aside>
    </div>
  )
}
