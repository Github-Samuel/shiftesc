// What can be done to processes: end, suspend, slow down, free. Each tells the user how it went.
import { invoke } from '@tauri-apps/api/core'
import { setSettings, settings } from '../../settings'
import { appName, selection, setSelection, setSuspended, suspended, type Row } from '../../state'
import { copy, freeMemory, say, setConfirm, type MenuEntry } from '../../ui'
import type { Target } from './model'

/** What an action on `row` applies to. A row outside the selection stands alone; otherwise the selection does. */
export function targetOf(picked: Row[], row?: Row): Target {
  const list = row && !selection().has(row.key) ? [row] : picked.length ? picked : row ? [row] : []
  if (list.length === 1) return { name: appName(list[0].name), pids: list[0].pids, count: list[0].count, rolled: false }
  const pids = [...new Set(list.flatMap((r) => r.pids))]
  return { name: `${pids.length} processes`, pids, count: pids.length, rolled: true }
}

export const isSuspended = (pids: number[]) => pids.length > 0 && pids.every((pid) => suspended().has(pid))
const isExcluded = (row: Row) => settings.exclude.includes(row.name.toLowerCase())

async function end(t: Target, tree: boolean) {
  try {
    const n = await invoke<number>('end_processes', { pids: t.pids, tree })
    say(n === 1 ? `Ended ${t.name}.` : `Ended ${n} processes.`)
  } catch (e) {
    say(`Couldn't end ${t.name}: ${String(e).trim() || 'access denied'}. Windows protects some processes.`, true)
  }
}

export function askEnd(t: Target, tree: boolean) {
  if (!t.pids.length) return
  if (t.count === 1 && !tree && !settings.confirmEnd) return end(t, false)
  setConfirm({
    title: tree ? `End ${t.name} and everything it started?` : t.count === 1 || t.rolled ? `End ${t.name}?` : `End all ${t.count} ${t.name} processes?`,
    body: 'Anything unsaved in them is lost.',
    action: tree ? 'End process tree' : t.count === 1 ? 'End task' : `End ${t.count} processes`,
    danger: true,
    run: () => end(t, tree),
  })
}

export async function suspend(t: Target, on: boolean) {
  try {
    await invoke('set_suspended', { pids: t.pids, suspended: on })
    setSuspended((s) => {
      for (const pid of t.pids) on ? s.add(pid) : s.delete(pid)
      return s
    })
    say(on ? `${t.name} is suspended. It uses no processor until you resume it.` : `${t.name} is running again.`)
  } catch (e) {
    say(`Couldn't ${on ? 'suspend' : 'resume'} ${t.name}: ${e}.`, true)
  }
}

async function efficiency(t: Target, on: boolean) {
  try {
    await invoke('set_efficiency', { pids: t.pids, on })
    say(on ? `${t.name} is in efficiency mode: low priority, and it no longer pushes the processor to full speed.` : `${t.name} runs at full speed again.`)
  } catch (e) {
    say(`Couldn't change ${t.name}: ${e}.`, true)
  }
}

function toggleExcluded(row: Row) {
  const id = row.name.toLowerCase()
  const off = isExcluded(row)
  setSettings('exclude', (list) => (off ? list.filter((x) => x !== id) : [...list, id]))
  say(off ? `The Cleaner trims ${appName(row.name)} again.` : `The Cleaner now leaves ${appName(row.name)} alone.`)
}

export const searchOnline = (row: Row) => invoke('open_url', { url: `https://www.google.com/search?q=${encodeURIComponent(`${row.name} process what is it`)}` }).catch((e) => say(String(e), true))

/** The right-click menu of a row. `t` is what the actions apply to: the row, or the whole selection. */
export function rowMenu(row: Row, t: Target, showDetails: () => void): MenuEntry[] {
  const many = t.pids.length > row.pids.length
  const priority = (level: string, label: string): MenuEntry => ({
    label: `Priority: ${label}`,
    run: () =>
      Promise.all(t.pids.map((pid) => invoke('set_priority', { pid, level })))
        .then(() => say(`${t.name} now runs at ${label.toLowerCase()} priority.`))
        .catch((e) => say(`Couldn't change priority: ${e}`, true)),
  })
  return [
    { label: t.count > 1 ? `End all ${t.count}` : 'End task', danger: true, run: () => askEnd(t, false) },
    { label: 'End process tree', danger: true, run: () => askEnd(t, true) },
    isSuspended(t.pids) ? { label: 'Resume', run: () => void suspend(t, false) } : { label: 'Suspend', run: () => void suspend(t, true) },
    { label: 'Efficiency mode: on', run: () => void efficiency(t, true) },
    { label: 'Efficiency mode: off', run: () => void efficiency(t, false) },
    {},
    { label: many ? 'Free their memory' : 'Free its memory', run: () => void freeMemory(t) },
    ...(many
      ? []
      : [
          { label: isExcluded(row) ? 'Let the Cleaner trim it' : 'Keep the Cleaner off it', run: () => toggleExcluded(row) },
          {},
          {
            label: 'Details',
            run: () => {
              setSelection(new Set([row.key]))
              showDetails()
            },
          },
          ...(row.exe
            ? [
                { label: 'Show file location', run: () => void invoke('reveal', { path: row.exe }) },
                { label: 'Copy path', run: () => void copy(row.exe, 'Path') },
                { label: 'Properties', run: () => void invoke('show_properties', { path: row.exe }) },
              ]
            : []),
          ...(row.count === 1 ? [{ label: 'Copy PID', run: () => void copy(String(row.pid), 'PID') }] : []),
          { label: 'Search online', run: () => void searchOnline(row) },
        ]),
    {},
    priority('high', 'High'),
    priority('above', 'Above normal'),
    priority('normal', 'Normal'),
    priority('below', 'Below normal'),
    priority('low', 'Low'),
  ]
}
