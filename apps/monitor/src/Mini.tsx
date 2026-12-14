import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Show, createSignal, onMount } from 'solid-js'
import { fmtPct, fmtRate } from './state'

interface Vitals {
  cpu: number
  mem: number
  gpu: number | null
  gpu_temp: number | null
  net: number
}
import { I } from './ui'

/** The small always-on-top strip: the readings worth watching during a game. */
export function Mini() {
  const [s, setS] = createSignal<Vitals | null>(null)
  onMount(() => void listen<Vitals>('vitals', (e) => setS(e.payload)))
  const Reading = (p: { name: string; value: string; pct?: number; color: string }) => (
    <span class="mini-reading" style={{ '--c': `var(${p.color})` }} data-tauri-drag-region>
      <span data-tauri-drag-region>{p.name}</span>
      <b data-tauri-drag-region>{p.value}</b>
      <Show when={p.pct !== undefined}>
        <span class="track">
          <i style={{ transform: `scaleX(${Math.min(1, (p.pct ?? 0) / 100)})` }} />
        </span>
      </Show>
    </span>
  )
  return (
    <div class="mini" data-tauri-drag-region>
      <Reading name="CPU" value={fmtPct(s()?.cpu ?? 0)} pct={s()?.cpu ?? 0} color="--k-folder" />
      <Reading name="RAM" value={fmtPct(s()?.mem ?? 0)} pct={s()?.mem ?? 0} color="--k-video" />
      <Show when={s()?.gpu != null}>
        <Reading name="GPU" value={`${fmtPct(s()!.gpu!)}${s()!.gpu_temp != null ? ` ${s()!.gpu_temp!.toFixed(0)}°` : ''}`} pct={s()!.gpu!} color="--k-image" />
      </Show>
      <Reading name="Net" value={fmtRate(s()?.net ?? 0)} color="--mark" />
      <button class="tool" title="Open ShiftEsc" onClick={() => invoke('open_main')}>
        <I name="max" size={12} />
      </button>
      <button class="tool" title="Close the mini monitor" onClick={() => getCurrentWindow().close()}>
        <I name="close" size={13} />
      </button>
    </div>
  )
}
