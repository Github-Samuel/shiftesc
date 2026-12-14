import { invoke } from '@tauri-apps/api/core'
import { Show, createResource, type JSX } from 'solid-js'
import { resetSettings, setSettings, setTab, settings } from '../settings'
import { elevated } from '../state'
import { AdminBanner, Choice, Switch, say, setConfirm } from '../ui'

interface Hooks {
  autostart: boolean
  replaces_taskmgr: boolean
  /** Task Manager is replaced by a copy of ShiftEsc that has moved or is gone. */
  taskmgr_stale: boolean
}

const Row = (p: { name: string; about: string; children: JSX.Element }) => (
  <div class="opt">
    <span class="opt-text">
      <b>{p.name}</b>
      <span>{p.about}</span>
    </span>
    {p.children}
  </div>
)

export function Settings() {
  const [hooks, { refetch }] = createResource(() => invoke<Hooks>('system_hooks'))

  const setHook = (command: string, on: boolean, done: string) =>
    invoke(command, { on })
      .then(() => say(done))
      .catch((e) => say(`That wasn't changed: ${e}.`, true))
      .finally(refetch)

  return (
    <div class="page settings">
      <div class="page-main narrow">
        <h3 class="section first">Look</h3>
        <div class="group">
          <Row name="Theme" about="Dark is easier on the eyes next to a game. Match Windows follows your system setting.">
            <Choice
              label="Theme"
              value={settings.theme}
              options={
                [
                  ['dark', 'Dark'],
                  ['light', 'Light'],
                  ['system', 'Match Windows'],
                ] as const
              }
              set={(v) => setSettings('theme', v)}
            />
          </Row>
          <Row name="Mini monitor" about="A small strip of processor, memory, graphics and network that stays above everything, games in borderless mode included.">
            <button class="btn small" onClick={() => invoke('toggle_mini').catch((e) => say(String(e), true))}>
              Open or close
            </button>
          </Row>
          <Row name="Keep on top" about="ShiftEsc stays above other windows, games in borderless mode included.">
            <Switch on={settings.onTop} set={(on) => setSettings('onTop', on)} label="Keep on top" />
          </Row>
        </div>

        <h3 class="section">Behaviour</h3>
        <div class="group">
          <Row
            name="Close to the tray"
            about="The close button unloads the window and ShiftEsc keeps running by the clock, using very little memory, so alerts, rules, cleaning and the 24-hour history carry on. Opening it again takes a second. Quit from the tray icon."
          >
            <Switch on={settings.closeToTray} set={(on) => setSettings('closeToTray', on)} label="Close to the tray" />
          </Row>
          <Row name="Update speed" about="Faster costs a little more processor. While ShiftEsc is out of sight it reads every 5 seconds instead.">
            <Choice
              label="Update speed"
              value={settings.rate}
              options={
                [
                  [500, 'Fast'],
                  [1000, 'Normal'],
                  [3000, 'Slow'],
                ] as const
              }
              set={(v) => setSettings('rate', v)}
            />
          </Row>
          <Row name="Ask before ending a task" about="Ending several processes or a whole tree always asks first.">
            <Switch on={settings.confirmEnd} set={(on) => setSettings('confirmEnd', on)} label="Ask before ending a task" />
          </Row>
          <Row name="Open where I left off" about="Start on the tab that was showing last time instead of Processes.">
            <Switch on={settings.rememberTab} set={(on) => setSettings('rememberTab', on)} label="Open where I left off" />
          </Row>
        </div>

        <h3 class="section">Memory</h3>
        <div class="group">
          <Row
            name="Free memory when it runs high"
            about={
              settings.auto.enabled
                ? `On: cleans at ${settings.auto.threshold}% in use, at most every ${settings.auto.cooldownMinutes} min.`
                : 'Off. What gets freed and when is chosen in the Cleaner.'
            }
          >
            <button class="btn small" onClick={() => setTab('cleaner')}>
              Open Cleaner
            </button>
            <Switch on={settings.auto.enabled} set={(on) => setSettings('auto', 'enabled', on)} label="Free memory automatically" />
          </Row>
          <Row
            name="Apps the Cleaner leaves alone"
            about={settings.exclude.length ? settings.exclude.map((x) => x.replace(/\.exe$/, '')).join(', ') : 'None. Untick apps in the Cleaner, or right-click a process.'}
          >
            <Show when={settings.exclude.length}>
              <button class="btn small" onClick={() => setSettings('exclude', [])}>
                Clear
              </button>
            </Show>
          </Row>
        </div>

        <h3 class="section">Windows</h3>
        <AdminBanner>Replacing Task Manager, the deeper memory cleans and most services need administrator rights.</AdminBanner>
        <div class="group">
          <Row name="Start with Windows" about="Opens ShiftEsc when you sign in.">
            <Switch
              on={hooks()?.autostart ?? false}
              set={(on) => setHook('set_autostart', on, on ? 'ShiftEsc now starts with Windows.' : 'ShiftEsc no longer starts with Windows.')}
              label="Start with Windows"
            />
          </Row>
          <Row
            name="Open instead of Task Manager"
            about={
              hooks()?.taskmgr_stale
                ? `Task Manager is set to open a copy of ShiftEsc that is no longer where it was, so right now it opens nothing. ${elevated() ? 'Switch this off and on again to point it here.' : 'Restart ShiftEsc as administrator and it is put right.'}`
                : `Ctrl+Shift+Esc and every other way of opening Task Manager open ShiftEsc instead. Turn it off here, or uninstall ShiftEsc, to get Task Manager back. If you move ShiftEsc's file by hand, turn this off first.${elevated() ? '' : ' Needs administrator rights.'}`
            }
          >
            <Switch
              on={hooks()?.replaces_taskmgr ?? false}
              set={(on) => setHook('set_replace_taskmgr', on, on ? 'ShiftEsc now opens in place of Task Manager.' : 'Task Manager is back.')}
              label="Open instead of Task Manager"
            />
          </Row>
          <Row name="Administrator rights" about={elevated() ? 'ShiftEsc is running as administrator.' : 'ShiftEsc is running with your normal rights.'}>
            <em class="tag" classList={{ ok: elevated() }}>
              {elevated() ? 'Administrator' : 'Standard'}
            </em>
          </Row>
        </div>

        <h3 class="section">Keys</h3>
        <dl class="keys">
          <dt>Ctrl+1 to Ctrl+7</dt>
          <dd>Switch tab</dd>
          <dt>Ctrl+F</dt>
          <dd>Filter the list</dd>
          <dt>Ctrl+M</dt>
          <dd>Free memory</dd>
          <dt>Space</dt>
          <dd>Pause and resume updates</dd>
          <dt>Ctrl+click, Shift+click</dt>
          <dd>Select several processes</dd>
          <dt>Enter</dt>
          <dd>Details of the selected process</dd>
          <dt>Delete</dt>
          <dd>End what is selected</dd>
        </dl>

        <div class="reset">
          <button
            class="btn"
            onClick={() =>
              setConfirm({
                title: 'Put every setting back?',
                body: 'Theme, update speed, Cleaner choices and the apps it leaves alone all return to how they started. Start with Windows and the Task Manager switch stay as they are.',
                action: 'Reset settings',
                run: () => {
                  resetSettings()
                  say('Settings are back to how they started.')
                },
              })
            }
          >
            Reset settings
          </button>
        </div>
      </div>
    </div>
  )
}
