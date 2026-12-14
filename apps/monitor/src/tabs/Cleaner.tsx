import { For, Match, Switch } from 'solid-js'
import { setSettings, settings, type CleanerPage } from '../settings'
import { Browsers } from './cleaner/Browsers'
import { Junk } from './cleaner/Junk'
import { Memory } from './cleaner/Memory'
import { Programs } from './cleaner/Programs'
import { Space } from './cleaner/Space'

const PAGES: { id: CleanerPage; name: string; about: string }[] = [
  { id: 'memory', name: 'Memory', about: 'Free memory apps are holding' },
  { id: 'junk', name: 'Junk files', about: 'Leftovers Windows and apps no longer need' },
  { id: 'browsers', name: 'Browsers', about: 'Cache, cookies and history' },
  { id: 'space', name: 'Disk space', about: 'What fills a drive, and files stored twice' },
  { id: 'programs', name: 'Programs', about: 'Uninstall what you no longer use' },
]

export function Cleaner() {
  return (
    <div class="cleaner-shell">
      <nav class="subnav" aria-label="Parts of the Cleaner">
        <For each={PAGES}>
          {(page) => (
            <button classList={{ on: settings.cleanerPage === page.id }} title={page.about} onClick={() => setSettings('cleanerPage', page.id)}>
              {page.name}
            </button>
          )}
        </For>
      </nav>
      <Switch>
        <Match when={settings.cleanerPage === 'memory'}>
          <Memory />
        </Match>
        <Match when={settings.cleanerPage === 'junk'}>
          <Junk />
        </Match>
        <Match when={settings.cleanerPage === 'browsers'}>
          <Browsers />
        </Match>
        <Match when={settings.cleanerPage === 'space'}>
          <Space />
        </Match>
        <Match when={settings.cleanerPage === 'programs'}>
          <Programs />
        </Match>
      </Switch>
    </div>
  )
}
