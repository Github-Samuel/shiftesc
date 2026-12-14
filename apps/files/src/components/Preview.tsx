import { convertFileSrc } from '@tauri-apps/api/core'
import { Match, Show, Switch, createMemo, createResource, createSignal } from 'solid-js'
import { fmtDateLong, fmtSize, plural } from '../lib/format'
import { ipc, thumbUrl } from '../lib/ipc'
import { browserAudio, browserImage, browserVideo, hasThumb, kindLabel } from '../lib/kinds'
import { activePane } from '../lib/store'
import { KindIcon } from './Icon'

const TEXT_LIMIT = 200_000

export function Preview() {
  const pane = () => activePane()
  const item = createMemo(() => {
    const sel = pane().selected()
    return sel.length === 1 ? sel[0] : null
    // A folder refresh makes new item objects: only a real change should restart a preview.
  }, undefined, { equals: (a, b) => a?.path === b?.path && a?.modified === b?.modified && a?.size === b?.size })
  const many = () => pane().selected().length

  const textual = () => {
    const it = item()
    return it && !it.dir && (it.kind === 'code' || it.kind === 'text' || (it.kind === 'other' && it.size < TEXT_LIMIT)) ? it : null
  }
  const [text] = createResource(
    () => textual()?.path,
    (path) => ipc.readText(path, TEXT_LIMIT).catch(() => null),
  )
  const [details] = createResource(
    () => item()?.path,
    (path) => ipc.details(path).catch(() => null),
  )
  const [dims, setDims] = createSignal('')

  return (
    <aside class="preview">
      <Show
        when={item()}
        fallback={
          <div class="preview-empty">
            <Show when={many() > 1} fallback={<p>Select a file to see it here.</p>}>
              <p>{plural(many(), 'item')} selected</p>
            </Show>
          </div>
        }
        keyed
      >
        {(it) => (
          <>
            <div class="preview-art">
              <Switch fallback={<KindIcon kind={it.kind} size={96} />}>
                <Match when={browserImage(it.ext)}>
                  <img
                    src={`${convertFileSrc(it.path)}?m=${it.modified}`}
                    draggable={false}
                    onLoad={(e) => setDims(`${e.currentTarget.naturalWidth} × ${e.currentTarget.naturalHeight}`)}
                  />
                </Match>
                <Match when={browserVideo(it.ext)}>
                  <video src={convertFileSrc(it.path)} controls preload="metadata" />
                </Match>
                <Match when={browserAudio(it.ext)}>
                  <div class="audio">
                    <KindIcon kind="audio" size={72} />
                    <audio src={convertFileSrc(it.path)} controls preload="metadata" />
                  </div>
                </Match>
                <Match when={textual() && text() && !text()!.binary}>
                  <pre class="text">
                    {text()!.text}
                    {text()!.truncated ? '\n\n[Preview stops here. Open the file to see the rest.]' : ''}
                  </pre>
                </Match>
                <Match when={hasThumb(it.kind, it.ext)}>
                  <img src={thumbUrl(it.path, 512, it.modified)} draggable={false} />
                </Match>
              </Switch>
            </div>

            <h3 class="preview-name">{it.name}</h3>
            <dl class="facts">
              <dt>Kind</dt>
              <dd>{kindLabel(it.kind, it.ext)}</dd>
              <dt>Size</dt>
              <dd>
                <Show when={pane().sizeOf(it) !== undefined} fallback="Not measured">
                  {fmtSize(pane().sizeOf(it)!)}
                </Show>
              </dd>
              <Show when={browserImage(it.ext) && dims()}>
                <dt>Pixels</dt>
                <dd>{dims()}</dd>
              </Show>
              <Show when={it.dir && details()?.children != null}>
                <dt>Contains</dt>
                <dd>{plural(details()!.children!, 'item')}</dd>
              </Show>
              <dt>Modified</dt>
              <dd>{fmtDateLong(it.modified)}</dd>
              <dt>Created</dt>
              <dd>{fmtDateLong(it.created)}</dd>
              <Show when={details()?.accessed}>
                <dt>Opened</dt>
                <dd>{fmtDateLong(details()!.accessed)}</dd>
              </Show>
              <dt>Where</dt>
              <dd class="wrap">{it.where}</dd>
            </dl>
          </>
        )}
      </Show>
    </aside>
  )
}
