import { invoke } from '@tauri-apps/api/core'

export interface Entry {
  name: string
  dir: boolean
  size: number
  modified: number
  created: number
  attrs: number
}

export interface Hit extends Entry {
  dir_path: string
}

export interface Drive {
  path: string
  label: string
  fs: string
  kind: number
  total: number
  free: number
}

export interface Place {
  name: string
  icon: string
  path: string
}

export interface TransferEvent {
  id: string
  state: 'running' | 'done' | 'cancelled' | 'error'
  mv: boolean
  dest: string
  done: number
  total: number
  filesDone: number
  filesTotal: number
  current: string
  error: string | null
  created: string[]
}

export interface Details {
  entry: Entry
  accessed: number
  children: number | null
}

export const ipc = {
  initialPath: () => invoke<string | null>('initial_path'),
  cancelJob: (id: string) => invoke('cancel_job', { id }),
  listDir: (path: string) => invoke<Entry[]>('list_dir', { path }),
  pathKind: (path: string) => invoke<number>('path_kind', { path }),
  details: (path: string) => invoke<Details>('details', { path }),
  createDir: (path: string) => invoke('create_dir', { path }),
  createFile: (path: string) => invoke('create_file', { path }),
  rename: (from: string, to: string) => invoke('rename_path', { from, to }),
  deletePaths: (paths: string[], permanent: boolean) => invoke('delete_paths', { paths, permanent }),
  countConflicts: (sources: string[], dest: string) => invoke<number>('count_conflicts', { sources, dest }),
  transfer: (id: string, sources: string[], dest: string, mv: boolean, conflict: string) =>
    invoke('transfer', { id, sources, dest, mv, conflict }),
  readText: (path: string, max: number) =>
    invoke<{ text: string; truncated: boolean; binary: boolean }>('read_text', { path, max }),
  hashFile: (path: string) => invoke<string>('hash_file', { path }),
  zipCreate: (sources: string[], destDir: string, name: string) =>
    invoke<string>('zip_create', { sources, destDir, name }),
  zipExtract: (archive: string) => invoke<string>('zip_extract', { archive }),
  search: (id: string, root: string, query: string, hidden: boolean) =>
    invoke('search', { id, root, query, hidden }),
  folderSizes: (id: string, paths: string[]) => invoke('folder_sizes', { id, paths }),
  watchDirs: (dirs: string[]) => invoke('watch_dirs', { dirs }),
  drives: () => invoke<Drive[]>('drives'),
  places: () => invoke<Place[]>('places'),
  openPath: (path: string) => invoke('open_path', { path }),
  openWith: (path: string) => invoke('open_with', { path }),
  showProperties: (path: string) => invoke('show_properties', { path }),
  openTerminal: (dir: string) => invoke('open_terminal', { dir }),
  openInEditor: (path: string) => invoke('open_in_editor', { path }),
  clipboardSetFiles: (paths: string[]) => invoke('clipboard_set_files', { paths }),
  clipboardGetFiles: () => invoke<string[]>('clipboard_get_files'),
  loadState: () => invoke<string | null>('load_state'),
  saveState: (json: string) => invoke('save_state', { json }),
  getFolderHandler: () => invoke<boolean>('get_folder_handler'),
  setFolderHandler: (enabled: boolean) => invoke('set_folder_handler', { enabled }),
}

export const thumbUrl = (path: string, size: number, stamp: number) =>
  `http://thumb.localhost/?p=${encodeURIComponent(path)}&s=${size}&m=${stamp}`
