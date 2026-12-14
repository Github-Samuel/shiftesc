import { cleanError, plural } from './format'
import { ipc } from './ipc'
import type { Item, Pane } from './pane'
import { HOME, base, driveOf, join, parent, samePath } from './paths'
import { setSettings, settings } from './settings'
import {
  activePane,
  activeTab,
  ask,
  busy,
  closeTab,
  cutPaths,
  cycleTab,
  activeTabId,
  isPinned,
  newTab,
  openLocation,
  otherPane,
  setCutPaths,
  setPaletteOpen,
  toast,
  togglePin,
  toggleSplit,
  type MenuItem,
} from './store'

const fail = (e: unknown) => toast(cleanError(e), 'error')
let xferSeq = 0

export function openItem(pane: Pane, item: Item, o: { tab?: boolean } = {}) {
  if (item.dir) {
    if (o.tab) newTab(item.path)
    else pane.navigate(item.path)
  } else {
    ipc.openPath(item.path).catch(fail)
  }
}

export function openSelection() {
  const pane = activePane()
  const sel = pane.selected()
  if (sel.length === 1) openItem(pane, sel[0])
  else sel.filter((it) => !it.dir).slice(0, 12).forEach((it) => ipc.openPath(it.path).catch(fail))
}

export async function transferTo(sources: string[], dest: string, mv: boolean) {
  if (!sources.length) return
  if (dest === HOME) {
    toast('Pick a folder or drive to put these in.')
    return
  }
  const clashes = await ipc.countConflicts(sources, dest)
  let conflict = 'rename'
  if (clashes > 0) {
    const r = await ask({
      title: clashes === 1 ? 'One item is already there' : `${clashes} items are already there`,
      body: `"${base(dest)}" has ${clashes === 1 ? 'something' : 'things'} with the same name. Folders are merged when you replace.`,
      buttons: [
        { label: 'Skip', value: 'skip' },
        { label: 'Keep both', value: 'rename' },
        { label: 'Replace', value: 'replace', kind: 'danger' },
      ],
    })
    if (!r) return
    conflict = r.button
  }
  ipc.transfer(`xfer:${++xferSeq}:${Date.now()}`, sources, dest, mv, conflict).catch(fail)
}

export function copySelection(cut: boolean) {
  const paths = activePane().selected().map((it) => it.path)
  if (!paths.length) return
  ipc
    .clipboardSetFiles(paths)
    .then(() => {
      setCutPaths(new Set(cut ? paths : []))
      toast(`${plural(paths.length, 'item')} ${cut ? 'cut' : 'copied'}.`)
    })
    .catch(fail)
}

export async function paste(into?: string) {
  const dest = into ?? activePane().path()
  const files = await ipc.clipboardGetFiles()
  if (!files.length) {
    toast('Nothing to paste. Copy some files first.')
    return
  }
  const cut = cutPaths()
  const mv = cut.size === files.length && files.every((f) => cut.has(f))
  transferTo(files, dest, mv)
}

export async function deleteSelection(permanent: boolean) {
  const pane = activePane()
  const sel = pane.selected()
  if (!sel.length) return
  const what = sel.length === 1 ? `"${sel[0].name}"` : plural(sel.length, 'item')
  if (permanent) {
    const r = await ask({
      title: `Delete ${what} for good?`,
      body: 'This skips the Recycle Bin. It can’t be undone.',
      buttons: [
        { label: 'Cancel', value: 'cancel' },
        { label: 'Delete for good', value: 'ok', kind: 'danger' },
      ],
    })
    if (r?.button !== 'ok') return
  }
  const rows = pane.rows()
  const after = rows.find((it, i) => !pane.selection().has(it.path) && i > rows.findIndex((x) => x.path === sel[0].path))
  const done = await busy(`Deleting ${what}`, ipc.deletePaths(sel.map((it) => it.path), permanent).then(() => true))
  await pane.reload(true)
  if (done) {
    if (after) pane.focusItem(after.path)
    if (!permanent) toast(`Moved ${what} to the Recycle Bin.`)
  }
}

export function startRename() {
  const pane = activePane()
  const sel = pane.selected()
  if (sel.length === 1) pane.setRenaming(sel[0].path)
}

export async function commitRename(pane: Pane, item: Item, to: string) {
  pane.setRenaming(null)
  const name = to.trim()
  if (!name || name === item.name) return
  if (/[\\/:*?"<>|]/.test(name)) {
    toast('Names can’t contain \\ / : * ? " < > |', 'error')
    return
  }
  const target = join(item.where, name)
  try {
    await ipc.rename(item.path, target)
    await pane.reload(true)
    pane.focusItem(target)
  } catch (e) {
    fail(e)
  }
}

function freeName(pane: Pane, wanted: string): string {
  const taken = new Set(pane.items().map((it) => it.lower))
  if (!taken.has(wanted.toLowerCase())) return wanted
  const dot = wanted.lastIndexOf('.')
  const [stem, ext] = dot > 0 ? [wanted.slice(0, dot), wanted.slice(dot)] : [wanted, '']
  for (let n = 2; ; n++) {
    const candidate = `${stem} (${n})${ext}`
    if (!taken.has(candidate.toLowerCase())) return candidate
  }
}

export async function createNew(kind: 'folder' | 'file') {
  const pane = activePane()
  if (pane.path() === HOME || pane.search()) {
    toast('Open a folder first.')
    return
  }
  const name = freeName(pane, kind === 'folder' ? 'New folder' : 'New file.txt')
  const target = join(pane.path(), name)
  try {
    await (kind === 'folder' ? ipc.createDir(target) : ipc.createFile(target))
    await pane.reload(true)
    pane.focusItem(target)
    pane.setRenaming(target)
  } catch (e) {
    fail(e)
  }
}

export async function compressSelection() {
  const pane = activePane()
  const sel = pane.selected()
  if (!sel.length) return
  const dir = sel[0].where
  const stem = sel.length === 1 ? sel[0].name.replace(/\.[^.]+$/, '') || sel[0].name : base(dir)
  const made = await busy(`Compressing ${plural(sel.length, 'item')}`, ipc.zipCreate(sel.map((it) => it.path), dir, `${stem}.zip`))
  await pane.reload(true)
  if (made) pane.focusItem(join(dir, made))
}

export async function extractArchive(item: Item) {
  const pane = activePane()
  const made = await busy(`Extracting ${item.name}`, ipc.zipExtract(item.path))
  await pane.reload(true)
  if (made) pane.focusItem(join(item.where, made))
}

export function copyText(text: string, what: string) {
  navigator.clipboard.writeText(text).then(() => toast(`${what} copied.`), fail)
}

export async function copyHash(item: Item) {
  const hash = await busy(`Hashing ${item.name}`, ipc.hashFile(item.path))
  if (hash) copyText(hash, 'SHA-256')
}

export function focusPathBar() {
  window.dispatchEvent(new CustomEvent('helm:edit-path'))
}
export function focusFilter() {
  window.dispatchEvent(new CustomEvent('helm:focus-filter'))
}

export function cycleTheme() {
  const next = { system: 'dark', dark: 'light', light: 'system' } as const
  setSettings('theme', next[settings.theme])
  toast(`Theme: ${settings.theme === 'system' ? 'follows Windows' : settings.theme}.`)
}

export async function toggleFolderHandler() {
  try {
    const on = await ipc.getFolderHandler()
    if (!on) {
      const r = await ask({
        title: 'Open folders with Helm?',
        body: 'Folders opened from the desktop, other apps and the Run box will open here instead of Explorer. Only your user account is changed, and running this command again undoes it.',
        buttons: [
          { label: 'Cancel', value: 'cancel' },
          { label: 'Use Helm for folders', value: 'ok', kind: 'primary' },
        ],
      })
      if (r?.button !== 'ok') return
    }
    await ipc.setFolderHandler(!on)
    toast(on ? 'Folders open with Explorer again.' : 'Folders now open with Helm.')
  } catch (e) {
    fail(e)
  }
}

// ---- Commands: one list drives the palette and the keyboard ---------------------

export interface Command {
  id: string
  title: string
  keys?: string
  run: () => void
}

const here = () => activePane().path()
const needsFolder = (run: (dir: string) => void) => () => {
  if (here() === HOME) toast('Open a folder first.')
  else run(here())
}

export const commands: Command[] = [
  { id: 'palette', title: 'Find a command or go to a path', keys: 'Ctrl+K', run: () => setPaletteOpen(true) },
  { id: 'tab.new', title: 'New tab', keys: 'Ctrl+T', run: () => newTab(here()) },
  { id: 'tab.close', title: 'Close tab', keys: 'Ctrl+W', run: () => closeTab(activeTabId()) },
  { id: 'tab.next', title: 'Next tab', keys: 'Ctrl+Tab', run: () => cycleTab(1) },
  { id: 'tab.prev', title: 'Previous tab', keys: 'Ctrl+Shift+Tab', run: () => cycleTab(-1) },
  { id: 'split', title: 'Split view on or off', keys: 'Ctrl+\\', run: toggleSplit },
  {
    id: 'pane.switch',
    title: 'Switch to the other pane',
    keys: 'Tab',
    run: () => {
      const tab = activeTab()
      if (tab.panes().length > 1) tab.setActive(1 - tab.active())
    },
  },
  {
    id: 'pane.mirror',
    title: 'Show this folder in the other pane',
    run: () => otherPane()?.navigate(here()),
  },
  { id: 'nav.back', title: 'Back', keys: 'Alt+ArrowLeft', run: () => activePane().back() },
  { id: 'nav.forward', title: 'Forward', keys: 'Alt+ArrowRight', run: () => activePane().forward() },
  { id: 'nav.up', title: 'Up to the parent folder', keys: 'Alt+ArrowUp', run: () => activePane().up() },
  { id: 'nav.home', title: 'Go home', keys: 'Alt+Home', run: () => activePane().navigate(HOME) },
  { id: 'nav.path', title: 'Type a path', keys: 'Ctrl+L', run: focusPathBar },
  { id: 'refresh', title: 'Refresh', keys: 'F5', run: () => activePane().refresh() },
  { id: 'filter', title: 'Filter this folder, or search inside it', keys: 'Ctrl+F', run: focusFilter },
  { id: 'new.folder', title: 'New folder', keys: 'Ctrl+Shift+N', run: () => createNew('folder') },
  { id: 'new.file', title: 'New file', keys: 'Ctrl+N', run: () => createNew('file') },
  { id: 'copy', title: 'Copy', keys: 'Ctrl+C', run: () => copySelection(false) },
  { id: 'cut', title: 'Cut', keys: 'Ctrl+X', run: () => copySelection(true) },
  { id: 'paste', title: 'Paste', keys: 'Ctrl+V', run: () => paste() },
  { id: 'select.all', title: 'Select everything', keys: 'Ctrl+A', run: () => activePane().selectAll() },
  { id: 'rename', title: 'Rename', keys: 'F2', run: startRename },
  { id: 'delete', title: 'Move to the Recycle Bin', keys: 'Delete', run: () => deleteSelection(false) },
  { id: 'delete.hard', title: 'Delete for good', keys: 'Shift+Delete', run: () => deleteSelection(true) },
  { id: 'compress', title: 'Compress selection to a zip', run: compressSelection },
  {
    id: 'copy.path',
    title: 'Copy path',
    keys: 'Ctrl+Shift+C',
    run: () => {
      const sel = activePane().selected()
      copyText(sel.length ? sel.map((it) => it.path).join('\n') : here(), 'Path')
    },
  },
  {
    id: 'copy.other',
    title: 'Copy selection to the other pane',
    keys: 'F6',
    run: () => {
      const other = otherPane()
      if (other) transferTo(activePane().selected().map((it) => it.path), other.path(), false)
      else toast('Split the view first (Ctrl+\\).')
    },
  },
  {
    id: 'move.other',
    title: 'Move selection to the other pane',
    keys: 'Shift+F6',
    run: () => {
      const other = otherPane()
      if (other) transferTo(activePane().selected().map((it) => it.path), other.path(), true)
      else toast('Split the view first (Ctrl+\\).')
    },
  },
  { id: 'view.list', title: 'View as list', keys: 'Ctrl+1', run: () => setView('list') },
  { id: 'view.grid', title: 'View as grid', keys: 'Ctrl+2', run: () => setView('grid') },
  { id: 'hidden', title: 'Show or hide hidden files', keys: 'Ctrl+H', run: () => setSettings('showHidden', !settings.showHidden) },
  { id: 'sizes', title: 'Folder sizes on or off', keys: 'Ctrl+Shift+S', run: () => setSettings('folderSizes', !settings.folderSizes) },
  { id: 'preview', title: 'Preview panel on or off', keys: 'Ctrl+P', run: () => setSettings('preview', !settings.preview) },
  { id: 'sidebar', title: 'Sidebar on or off', keys: 'Ctrl+B', run: () => setSettings('sidebar', !settings.sidebar) },
  { id: 'pin', title: 'Pin or unpin this folder', keys: 'Ctrl+D', run: needsFolder(togglePin) },
  { id: 'terminal', title: 'Open a terminal here', keys: 'Ctrl+`', run: needsFolder((d) => ipc.openTerminal(d).catch(fail)) },
  { id: 'editor', title: 'Open this folder in VS Code', keys: 'Ctrl+Shift+E', run: needsFolder((d) => ipc.openInEditor(d).catch(fail)) },
  { id: 'explorer', title: 'Open this folder in Windows Explorer', run: needsFolder((d) => ipc.openPath(d).catch(fail)) },
  { id: 'theme', title: 'Switch theme', run: cycleTheme },
  { id: 'handler', title: 'Open folders with Helm instead of Explorer (on or off)', run: toggleFolderHandler },
]

function setView(v: 'list' | 'grid') {
  activePane().setView(v)
  setSettings('view', v)
}

const byKeys = new Map(commands.filter((c) => c.keys).map((c) => [c.keys!, c]))

export function keysOf(e: KeyboardEvent): string {
  const key = e.key.length === 1 ? e.key.toUpperCase() : e.key
  return `${e.ctrlKey ? 'Ctrl+' : ''}${e.altKey ? 'Alt+' : ''}${e.shiftKey ? 'Shift+' : ''}${key}`
}

export const commandFor = (e: KeyboardEvent) => byKeys.get(keysOf(e))

export const prettyKeys = (keys: string) =>
  keys.replace('ArrowLeft', '←').replace('ArrowRight', '→').replace('ArrowUp', '↑').replace('Delete', 'Del')

// ---- Context menus ----------------------------------------------------------------

const sep: MenuItem = {}

export function itemMenu(pane: Pane, item: Item): MenuItem[] {
  const sel = pane.selected()
  const many = sel.length > 1
  const out: MenuItem[] = []
  if (!many) {
    out.push({ label: 'Open', icon: item.dir ? 'folder' : 'open', keys: 'Enter', run: () => openItem(pane, item) })
    if (item.dir) {
      out.push({ label: 'Open in a new tab', icon: 'plus', run: () => newTab(item.path) })
      if (otherPane()) out.push({ label: 'Open in the other pane', icon: 'split', run: () => otherPane()!.navigate(item.path) })
    } else {
      out.push({ label: 'Open with…', run: () => ipc.openWith(item.path).catch(fail) })
    }
    if (pane.search()) out.push({ label: 'Show in its folder', icon: 'folder', run: () => pane.navigate(item.where, { select: item.path }) })
    out.push(sep)
  }
  out.push(
    { label: 'Cut', icon: 'cut', keys: 'Ctrl+X', run: () => copySelection(true) },
    { label: 'Copy', icon: 'copy', keys: 'Ctrl+C', run: () => copySelection(false) },
  )
  if (!many && item.dir) out.push({ label: 'Paste into this folder', icon: 'paste', run: () => paste(item.path) })
  if (otherPane()) {
    out.push({ label: 'Copy to the other pane', keys: 'F6', run: () => transferTo(sel.map((it) => it.path), otherPane()!.path(), false) })
    out.push({ label: 'Move to the other pane', keys: 'Shift+F6', run: () => transferTo(sel.map((it) => it.path), otherPane()!.path(), true) })
  }
  out.push(sep)
  if (!many) out.push({ label: 'Rename', icon: 'pencil', keys: 'F2', run: startRename })
  out.push({ label: 'Compress to zip', icon: 'archive', run: compressSelection })
  if (!many && item.ext === 'zip') out.push({ label: 'Extract here', icon: 'archive', run: () => extractArchive(item) })
  out.push({ label: 'Move to Recycle Bin', icon: 'trash', keys: 'Del', danger: true, run: () => deleteSelection(false) })
  out.push(sep)
  out.push({ label: many ? 'Copy paths' : 'Copy path', keys: 'Ctrl+Shift+C', run: () => copyText(sel.map((it) => it.path).join('\n'), 'Path') })
  if (!many) {
    if (!item.dir) out.push({ label: 'Copy SHA-256', run: () => copyHash(item) })
    if (item.dir) {
      out.push({ label: isPinned(item.path) ? 'Unpin from sidebar' : 'Pin to sidebar', icon: 'star', run: () => togglePin(item.path) })
      out.push({ label: 'Open a terminal here', icon: 'terminal', run: () => ipc.openTerminal(item.path).catch(fail) })
    }
    out.push({ label: 'Open in VS Code', icon: 'code', run: () => ipc.openInEditor(item.path).catch(fail) })
    out.push(sep)
    out.push({ label: 'Properties', icon: 'info', run: () => ipc.showProperties(item.path).catch(fail) })
  }
  return out
}

export function folderMenu(pane: Pane): MenuItem[] {
  const dir = pane.path()
  if (dir === HOME) return [{ label: 'Refresh', icon: 'refresh', keys: 'F5', run: () => pane.refresh() }]
  return [
    { label: 'New folder', icon: 'folder', keys: 'Ctrl+Shift+N', run: () => createNew('folder') },
    { label: 'New file', icon: 'doc', keys: 'Ctrl+N', run: () => createNew('file') },
    { label: 'Paste', icon: 'paste', keys: 'Ctrl+V', run: () => paste(dir) },
    sep,
    { label: 'Refresh', icon: 'refresh', keys: 'F5', run: () => pane.refresh() },
    { label: 'Select everything', keys: 'Ctrl+A', run: () => pane.selectAll() },
    sep,
    { label: isPinned(dir) ? 'Unpin from sidebar' : 'Pin to sidebar', icon: 'star', keys: 'Ctrl+D', run: () => togglePin(dir) },
    { label: 'Open a terminal here', icon: 'terminal', keys: 'Ctrl+`', run: () => ipc.openTerminal(dir).catch(fail) },
    { label: 'Open in VS Code', icon: 'code', run: () => ipc.openInEditor(dir).catch(fail) },
    { label: 'Copy path', run: () => copyText(dir, 'Path') },
    sep,
    { label: 'Properties', icon: 'info', run: () => ipc.showProperties(dir).catch(fail) },
  ]
}

/** Move within a drive, copy across drives; Ctrl forces copy, Shift forces move. */
export function dropMoves(sources: string[], dest: string, e: { ctrlKey: boolean; shiftKey: boolean }) {
  if (e.ctrlKey) return false
  if (e.shiftKey) return true
  return sources.every((s) => driveOf(s) === driveOf(dest))
}

export const dropAllowed = (sources: string[], dest: string | null): dest is string =>
  !!dest &&
  dest !== HOME &&
  !sources.some((s) => samePath(s, dest) || samePath(parent(s), dest) || dest.toLowerCase().startsWith(s.toLowerCase() + '\\'))
