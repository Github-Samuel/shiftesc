export type Kind =
  | 'folder'
  | 'image'
  | 'video'
  | 'audio'
  | 'code'
  | 'text'
  | 'doc'
  | 'archive'
  | 'app'
  | 'asset'
  | 'other'

const groups: Record<Exclude<Kind, 'folder' | 'other'>, string> = {
  image: 'png jpg jpeg gif webp bmp ico svg avif tif tiff heic psd dds tga',
  video: 'mp4 mkv mov avi webm wmv m4v flv',
  audio: 'mp3 wav ogg flac m4a aac opus wma mid awc',
  code: 'lua js ts tsx jsx mjs cjs rs py cs cpp c h hpp go java kt php rb sh ps1 bat cmd html css scss vue svelte sql luau gd swift',
  text: 'txt md log ini cfg conf toml yaml yml json xml csv env gitignore lock meta fxmanifest',
  doc: 'pdf doc docx xls xlsx ppt pptx odt rtf epub',
  archive: 'zip rar 7z tar gz bz2 xz zst rpf iso cab',
  app: 'exe msi dll lnk url appx sys scr com',
  asset: 'ytd ydr ydd yft ymap ytyp ybn ycd ymt ynd ynv ymf blend fbx obj glb gltf ttf otf woff woff2 unitypackage',
}

const byExt = new Map<string, Kind>()
for (const [kind, exts] of Object.entries(groups)) {
  for (const ext of exts.split(' ')) byExt.set(ext, kind as Kind)
}

const nouns: Record<Kind, string> = {
  folder: 'Folder',
  image: 'image',
  video: 'video',
  audio: 'audio',
  code: 'source',
  text: 'text',
  doc: 'document',
  archive: 'archive',
  app: 'program',
  asset: 'asset',
  other: 'file',
}

export function extOf(name: string): string {
  const i = name.lastIndexOf('.')
  return i > 0 ? name.slice(i + 1).toLowerCase() : ''
}

export const kindOf = (ext: string, dir: boolean): Kind => (dir ? 'folder' : (byExt.get(ext) ?? 'other'))

export function kindLabel(kind: Kind, ext: string): string {
  if (kind === 'folder') return 'Folder'
  if (!ext) return 'File'
  return `${ext.toUpperCase()} ${nouns[kind]}`
}

/** Files where the real Windows icon says more than a generic glyph. */
export const hasOwnIcon = (ext: string) => ext === 'exe' || ext === 'lnk' || ext === 'ico' || ext === 'msi' || ext === 'url'

export const hasThumb = (kind: Kind, ext: string) =>
  (kind === 'image' && ext !== 'dds' && ext !== 'tga' && ext !== 'psd') || kind === 'video' || hasOwnIcon(ext) || ext === 'pdf'

export const browserImage = (ext: string) => /^(png|jpe?g|gif|webp|bmp|ico|svg|avif)$/.test(ext)
export const browserVideo = (ext: string) => /^(mp4|webm|m4v|mov)$/.test(ext)
export const browserAudio = (ext: string) => /^(mp3|wav|ogg|flac|m4a|aac|opus)$/.test(ext)
