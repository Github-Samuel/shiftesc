import { Index, Show, createSignal } from 'solid-js'
import { fmtBytes, fmtPct, fmtRate, machine, sample, series } from '../../state'
import { Graph, freeMemory, freeing } from '../../ui'

/** The live graphs over the table: processor, memory, graphics, disk and network. */
export function Cards() {
  const [showCores, setShowCores] = createSignal(false)
  const s = () => sample()
  const memPct = () => (s() ? (s()!.mem_used / s()!.mem_total) * 100 : 0)
  const diskNow = () => (s()?.disk_read ?? 0) + (s()?.disk_write ?? 0)

  return (
    <>
      <section class="cards" style={{ '--n': s()?.gpu ? 5 : 4 }}>
        <button class="card" classList={{ on: showCores() }} style={{ '--c': 'var(--k-folder)' }} title="Show each core" onClick={() => setShowCores(!showCores())}>
          <span class="card-top">
            <span class="card-name">Processor</span>
            <b>{fmtPct(s()?.cpu ?? 0)}</b>
          </span>
          <Graph a={series().cpu} max={100} color="--k-folder" />
          <span class="card-sub">{machine()?.cpu || 'Reading'}</span>
        </button>
        <div class="card" style={{ '--c': 'var(--k-video)' }}>
          <span class="card-top">
            <span class="card-name">Memory</span>
            <b>{fmtPct(memPct())}</b>
          </span>
          <Graph a={series().mem} max={100} color="--k-video" />
          <span class="card-foot">
            <span class="card-sub">{s() ? `${fmtBytes(s()!.mem_used)} of ${fmtBytes(s()!.mem_total)}` : 'Reading'}</span>
            <button class="card-act" disabled={freeing()} title="Free what is ticked in the Cleaner (Ctrl+M)" onClick={() => freeMemory()}>
              {freeing() ? 'Freeing' : 'Free up'}
            </button>
          </span>
        </div>
        <Show when={s()?.gpu}>
          {(g) => (
            <div class="card" style={{ '--c': 'var(--k-image)' }}>
              <span class="card-top">
                <span class="card-name">Graphics</span>
                <b>{fmtPct(g().usage)}</b>
              </span>
              <Graph a={series().gpu} max={100} color="--k-image" />
              <span class="card-sub">
                {fmtBytes(g().mem_used)}
                <Show when={g().mem_total}> of {fmtBytes(g().mem_total)}</Show>
                <Show when={g().sensors}>, {g().sensors!.temp.toFixed(0)} °C</Show>
              </span>
            </div>
          )}
        </Show>
        <div class="card" style={{ '--c': 'var(--k-audio)' }}>
          <span class="card-top">
            <span class="card-name">Disk</span>
            <b>{fmtRate(diskNow())}</b>
          </span>
          <Graph a={series().read} b={series().write} color="--k-audio" />
          <span class="card-sub">
            Read {fmtRate(s()?.disk_read ?? 0)}, write {fmtRate(s()?.disk_write ?? 0)}
          </span>
        </div>
        <div class="card" style={{ '--c': 'var(--mark)' }}>
          <span class="card-top">
            <span class="card-name">Network</span>
            <b>{fmtRate((s()?.net_down ?? 0) + (s()?.net_up ?? 0))}</b>
          </span>
          <Graph a={series().down} b={series().up} color="--mark" />
          <span class="card-sub">
            Down {fmtRate(s()?.net_down ?? 0)}, up {fmtRate(s()?.net_up ?? 0)}
          </span>
        </div>
      </section>

      <Show when={showCores()}>
        <section class="cores">
          <Index each={series().cores}>
            {(core, i) => (
              <div class="core">
                <Graph a={core()} max={100} color="--k-folder" />
                <span>
                  Core {i} <b>{fmtPct(core()[core().length - 1] ?? 0)}</b>
                </span>
              </div>
            )}
          </Index>
        </section>
      </Show>
    </>
  )
}
