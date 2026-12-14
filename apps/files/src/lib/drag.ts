import { createSignal } from 'solid-js'
import { dropAllowed, dropMoves, transferTo } from './actions'

export interface DragState {
  paths: string[]
  x: number
  y: number
  target: string | null
  moves: boolean
  /** Files dragged in from another app. */
  external: boolean
}

export const [drag, setDrag] = createSignal<DragState | null>(null)

/** True for one tick after a drag ends, so the release isn't read as a click. */
let justDragged = false
export const wasDrag = () => justDragged

export function dropTargetAt(x: number, y: number): string | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-drop]')
  return el?.dataset.drop ?? null
}

/** Call on pointerdown over a row. Starts a drag once the pointer travels. */
export function armDrag(e: PointerEvent, getPaths: () => string[]) {
  if (e.button !== 0) return
  const [sx, sy] = [e.clientX, e.clientY]
  let paths: string[] | null = null

  const move = (ev: PointerEvent) => {
    if (!paths) {
      if (Math.hypot(ev.clientX - sx, ev.clientY - sy) < 6) return
      paths = getPaths()
      if (!paths.length) return stop()
    }
    const raw = dropTargetAt(ev.clientX, ev.clientY)
    const target = dropAllowed(paths, raw) ? raw : null
    setDrag({ paths, x: ev.clientX, y: ev.clientY, target, moves: target ? dropMoves(paths, target, ev) : true, external: false })
  }
  const up = (ev: PointerEvent) => {
    const state = drag()
    stop()
    if (!state) return
    justDragged = true
    setTimeout(() => (justDragged = false))
    if (state.target) transferTo(state.paths, state.target, dropMoves(state.paths, state.target, ev))
  }
  const key = (ev: KeyboardEvent) => ev.key === 'Escape' && stop()
  function stop() {
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', up)
    window.removeEventListener('keydown', key, true)
    setDrag(null)
  }
  window.addEventListener('pointermove', move)
  window.addEventListener('pointerup', up)
  window.addEventListener('keydown', key, true)
}

/** Files dropped in from Explorer or another app are copied to what's under the cursor. */
export async function listenExternalDrops() {
  const { getCurrentWebview } = await import('@tauri-apps/api/webview')
  let paths: string[] = []
  getCurrentWebview().onDragDropEvent((event) => {
    const p = event.payload
    if (p.type === 'leave') {
      setDrag(null)
      return
    }
    if (p.type === 'enter') paths = p.paths
    const x = p.position.x / devicePixelRatio
    const y = p.position.y / devicePixelRatio
    const raw = dropTargetAt(x, y)
    const target = dropAllowed(paths, raw) ? raw : null
    if (p.type === 'drop') {
      setDrag(null)
      if (target) transferTo(p.paths, target, false)
      return
    }
    setDrag({ paths, x, y, target, moves: false, external: true })
  })
}
