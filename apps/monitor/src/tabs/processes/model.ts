import type { Column } from '../../settings'

/** Height of one row of the table, in pixels. Rows are drawn only while in view. */
export const ROW = 32

export const COLUMNS: { id: Column; label: string; width: string }[] = [
  { id: 'pid', label: 'PID', width: '76px' },
  { id: 'cpu', label: 'Processor', width: '100px' },
  { id: 'mem', label: 'Memory', width: '172px' },
  { id: 'gpu', label: 'Graphics', width: '96px' },
  { id: 'disk', label: 'Disk', width: '100px' },
  { id: 'threads', label: 'Threads', width: '84px' },
]

/** What the backend's `details` command returns about one process. */
export interface Details {
  exe: string
  cmd: string
  cwd: string
  started: number
  parent: number
  parent_name: string
  threads: number
  handles: number
  priority: string
  modules: string[]
  connections: { local: string; remote: string; state: string }[]
}

/** What an action applies to: one row, or everything selected rolled into one. */
export interface Target {
  name: string
  pids: number[]
  count: number
  /** Several different rows rolled together, so `name` already says how many. */
  rolled: boolean
}
