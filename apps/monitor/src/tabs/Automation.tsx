import { invoke } from '@tauri-apps/api/core'
import { For, Show } from 'solid-js'
import { setSettings, settings, type Limit, type Priority } from '../settings'
import { appName, apps, game, sample, setGame, type GameState } from '../state'
import { AppIcon, AppPicker, Choice, I, Switch, say } from '../ui'

const PRIORITIES = [
  ['high', 'High'],
  ['above', 'Above'],
  ['normal', 'Normal'],
  ['below', 'Below'],
  ['low', 'Low'],
] as const

/** The icon of a named app, when it is running right now. */
const iconOf = (id: string) => apps().find((a) => a.id === id)?.exe ?? ''

/** A list of apps as removable chips, with a button to add another. */
function AppList(p: { ids: string[]; add: (id: string) => void; remove: (id: string) => void; label: string; empty: string }) {
  return (
    <div class="chips">
      <For each={p.ids} fallback={<span class="hint">{p.empty}</span>}>
        {(id) => (
          <span class="app-chip">
            <AppIcon path={iconOf(id)} size={14} />
            {appName(id)}
            <button title={`Remove ${appName(id)}`} onClick={() => p.remove(id)}>
              <I name="close" size={11} />
            </button>
          </span>
        )}
      </For>
      <AppPicker label={p.label} taken={p.ids} add={p.add} />
    </div>
  )
}

export function setGameMode(on: boolean) {
  if (on && !settings.game.suspend.length && !settings.game.clean && !settings.game.power) {
    return say('Game mode has nothing to do yet. Pick apps to freeze under Automation.', true)
  }
  invoke<GameState>('set_game_mode', { on })
    .then((state) => {
      setGame(state)
      say(state.active ? `Game mode is on. ${state.suspended} processes are frozen.` : 'Game mode is off. Everything is running again.')
    })
    .catch((e) => say(`Game mode didn't change: ${e}`, true))
}

export function Automation() {
  invoke<GameState>('game_state').then(setGame)

  const Alert = (p: { id: keyof typeof settings.alerts; what: string; unit: string; about: string }) => {
    const limit = () => settings.alerts[p.id]
    const set = (key: keyof Limit, value: number | boolean) => setSettings('alerts', p.id, key as any, value as any)
    const number = (key: 'over' | 'secs', min: number, max: number) => (
      <input
        type="number"
        min={min}
        max={max}
        value={limit()[key]}
        aria-label={key === 'over' ? 'Limit' : 'Seconds'}
        onChange={(e) => set(key, Math.max(min, Math.min(max, Number(e.currentTarget.value) || min)))}
      />
    )
    return (
      <div class="opt">
        <span class="opt-text">
          <b class="sentence">
            {p.what} over {number('over', 1, p.unit === '%' ? 100 : 110)} {p.unit} for {number('secs', 5, 3600)} seconds
          </b>
          <span>{p.about}</span>
        </span>
        <Switch on={limit().on} set={(on) => set('on', on)} label={`Alert: ${p.what}`} />
      </div>
    )
  }

  return (
    <div class="page">
      <div class="page-main narrow">
        <section class="hero game" classList={{ live: game().active }} style={{ '--c': 'var(--k-asset)' }}>
          <div class="hero-text">
            <h2>Game mode is {game().active ? 'on' : 'off'}</h2>
            <p>
              <Show when={game().active} fallback="Freezes the apps you pick so a game gets the whole machine, then brings them back exactly where they were.">
                {game().suspended} processes are frozen{game().game ? ` because ${appName(game().game)} is running` : ''}. They resume when it ends, or if ShiftEsc closes.
              </Show>
            </p>
          </div>
          <button class="btn" classList={{ primary: !game().active }} onClick={() => setGameMode(!game().active)}>
            {game().active ? 'End game mode' : 'Start game mode'}
          </button>
        </section>

        <h3 class="section">Game mode</h3>
        <div class="group">
          <div class="opt tall">
            <span class="opt-text">
              <b>Apps to freeze</b>
              <span>Frozen apps stop completely: no sound, no downloads, no messages. Leave out anything the game needs, such as its launcher or your voice chat.</span>
              <AppList
                ids={settings.game.suspend}
                label="Add app"
                empty="None yet."
                add={(id) => setSettings('game', 'suspend', (l) => [...l, id])}
                remove={(id) => setSettings('game', 'suspend', (l) => l.filter((x) => x !== id))}
              />
            </span>
          </div>
          <div class="opt tall">
            <span class="opt-text">
              <b>Start by itself with these games</b>
              <span>Game mode turns on when one of them starts and off when it closes.</span>
              <AppList
                ids={settings.game.games}
                label="Add game"
                empty="None yet."
                add={(id) => setSettings('game', 'games', (l) => [...l, id])}
                remove={(id) => setSettings('game', 'games', (l) => l.filter((x) => x !== id))}
              />
            </span>
            <Switch on={settings.game.auto} set={(on) => setSettings('game', 'auto', on)} label="Start game mode by itself" />
          </div>
          <div class="opt">
            <span class="opt-text">
              <b>Free memory when it starts</b>
              <span>Runs what is ticked in the Cleaner.</span>
            </span>
            <Switch on={settings.game.clean} set={(on) => setSettings('game', 'clean', on)} label="Free memory when game mode starts" />
          </div>
          <div class="opt">
            <span class="opt-text">
              <b>Switch to the High performance power plan</b>
              <span>Windows stops slowing the processor down to save power. Your usual plan comes back when game mode ends.</span>
            </span>
            <Switch on={settings.game.power} set={(on) => setSettings('game', 'power', on)} label="High performance power plan during game mode" />
          </div>
        </div>

        <h3 class="section">Alerts</h3>
        <div class="group">
          <Alert id="cpu" what="Processor" unit="%" about="The whole processor, all cores together." />
          <Alert id="mem" what="Memory" unit="%" about="Memory in use, not counting what Windows only caches." />
          <Alert id="app" what="Any one app" unit="%" about="One app holding this much of the processor, such as a stuck updater." />
          <Show when={sample()?.gpu?.sensors}>
            <Alert id="gpuTemp" what="Graphics card" unit="°C" about="Its temperature as the driver reports it." />
          </Show>
        </div>
        <p class="hint after">Alerts arrive as Windows notifications, also while ShiftEsc is minimized or in the tray. Each stays quiet for five minutes after it fires.</p>

        <h3 class="section">Always keep in efficiency mode</h3>
        <div class="group">
          <div class="opt tall">
            <span class="opt-text">
              <span>
                Windows runs these at low priority and stops them pushing the processor to full speed. They keep working, only slower, which suits launchers, updaters and chat apps you leave open.
                Unlike game mode nothing is frozen.
              </span>
              <AppList
                ids={settings.efficient}
                label="Add app"
                empty="None yet."
                add={(id) => setSettings('efficient', (l) => [...l, id])}
                remove={(id) => setSettings('efficient', (l) => l.filter((x) => x !== id))}
              />
            </span>
          </div>
        </div>

        <h3 class="section">Always run at a set priority</h3>
        <div class="group">
          <For each={Object.keys(settings.priorities)}>
            {(id) => (
              <div class="opt">
                <AppIcon path={iconOf(id)} size={20} />
                <span class="opt-text">
                  <b>{appName(id)}</b>
                </span>
                <Choice label={`Priority of ${appName(id)}`} value={settings.priorities[id]} options={PRIORITIES} set={(v: Priority) => setSettings('priorities', id, v)} />
                <button class="tool" title="Remove this rule" onClick={() => setSettings('priorities', id, undefined!)}>
                  <I name="close" size={14} />
                </button>
              </div>
            )}
          </For>
          <div class="opt">
            <span class="opt-text">
              <span>Windows forgets a priority when an app restarts. A rule here sets it again every time the app starts.</span>
            </span>
            <AppPicker label="Add rule" taken={Object.keys(settings.priorities)} add={(id) => setSettings('priorities', id, 'high')} />
          </div>
        </div>
      </div>
    </div>
  )
}
