import { Show } from 'solid-js'
import type { Kind } from '../lib/kinds'

const paths: Record<string, string> = {
  back: 'M15 5l-7 7 7 7',
  forward: 'M9 5l7 7-7 7',
  up: 'M12 19V5M5 12l7-7 7 7',
  refresh: 'M20 12a8 8 0 1 1-2.3-5.6M20 4v5h-5',
  search: 'M11 4a7 7 0 1 0 0 14a7 7 0 0 0 0-14zM20 20l-4-4',
  close: 'M6 6l12 12M18 6L6 18',
  plus: 'M12 5v14M5 12h14',
  chevron: 'M9 6l6 6-6 6',
  down: 'M6 9l6 6 6-6',
  grid: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
  list: 'M4 6h16M4 12h16M4 18h16',
  split: 'M4 5h16v14H4zM12 5v14',
  panel: 'M4 5h16v14H4zM15 5v14',
  sidebar: 'M4 5h16v14H4zM9 5v14',
  eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6a3 3 0 0 0 0-6z',
  star: 'M12 3l2.7 5.6 6.1.8-4.5 4.3 1.1 6.1L12 16.9 6.6 19.8l1.1-6.1L3.2 9.4l6.1-.8z',
  home: 'M4 11l8-7 8 7v9h-5v-6H9v6H4z',
  drive: 'M4 14h16v5H4zM6 14l2-9h8l2 9M16.5 16.5h.01',
  usb: 'M9 3h6v6H9zM7 9h10v8a4 4 0 0 1-4 4h-2a4 4 0 0 1-4-4z',
  user: 'M12 4a4 4 0 1 0 0 8a4 4 0 0 0 0-8zM4 21a8 8 0 0 1 16 0',
  desktop: 'M3 5h18v11H3zM9 20h6M12 16v4',
  download: 'M12 4v11M7 10l5 5 5-5M5 20h14',
  doc: 'M7 3h7l4 4v14H7zM14 3v4h4',
  image: 'M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15 9.5h.01',
  music: 'M9 18V5l10-2v13M9 18a3 3 0 1 1-6 0a3 3 0 0 1 6 0zM19 16a3 3 0 1 1-6 0a3 3 0 0 1 6 0z',
  video: 'M4 6h12v12H4zM16 10l5-3v10l-5-3',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13',
  copy: 'M9 9h11v11H9zM5 15V4h11',
  cut: 'M6 9a3 3 0 1 0 0-6a3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6a3 3 0 0 0 0 6zM8.1 7.9L20 20M8.1 16.1L20 4',
  paste: 'M8 4h8v3H8zM16 5h3v16H5V5h3',
  pencil: 'M4 20l1-4L16 5l3 3L8 19zM14 7l3 3',
  terminal: 'M4 5h16v14H4zM7 9l3 3-3 3M12 15h5',
  info: 'M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18zM12 11v6M12 7.5h.01',
  theme: 'M12 3a9 9 0 1 0 9 9a7 7 0 0 1-9-9z',
  sizes: 'M5 20V10M12 20V4M19 20v-7',
  archive: 'M4 4h16v4H4zM5 8v12h14V8M10 12h4',
  code: 'M8 7l-5 5 5 5M16 7l5 5-5 5',
  open: 'M14 4h6v6M20 4l-9 9M18 14v6H4V6h6',
  folder: 'M3 7.5A2.5 2.5 0 0 1 5.5 5h4l2 2.2h7A2.5 2.5 0 0 1 21 9.7v7.8a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5z',
  command: 'M9 9h6v6H9zM9 9V6.5A2.5 2.5 0 1 0 6.5 9zM15 9V6.5A2.5 2.5 0 1 1 17.5 9zM9 15v2.5A2.5 2.5 0 1 1 6.5 15zM15 15v2.5a2.5 2.5 0 1 0 2.5-2.5z',
  min: 'M5 12h14',
  max: 'M6 6h12v12H6z',
}

export function Icon(props: { name: string; size?: number; class?: string }) {
  return (
    <svg
      class={`icon ${props.class ?? ''}`}
      width={props.size ?? 16}
      height={props.size ?? 16}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d={paths[props.name] ?? paths.doc} />
    </svg>
  )
}

const FOLDER = 'M3 7.5A2.5 2.5 0 0 1 5.5 5h4l2 2.2h7A2.5 2.5 0 0 1 21 9.7v7.8a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5z'
const SHEET = 'M7.5 3h7L19 7.5V19a2 2 0 0 1-2 2H7.5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z'

/** The glyph for a file or folder, tinted by what kind of thing it is. */
export function KindIcon(props: { kind: Kind; size?: number }) {
  const color = () => `var(--k-${props.kind})`
  return (
    <svg class="kind-icon" width={props.size ?? 18} height={props.size ?? 18} viewBox="0 0 24 24" aria-hidden="true">
      <Show
        when={props.kind !== 'folder'}
        fallback={
          <>
            <path d={FOLDER} fill={color()} />
            <path d="M3 10.2h18" stroke="rgba(0,0,0,.18)" stroke-width="1" />
          </>
        }
      >
        <path d={SHEET} fill={color()} fill-opacity="0.2" stroke={color()} stroke-width="1.3" stroke-linejoin="round" />
        <path d="M14.5 3v4.5H19" fill="none" stroke={color()} stroke-width="1.3" stroke-linejoin="round" />
      </Show>
    </svg>
  )
}
