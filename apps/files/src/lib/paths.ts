export const HOME = 'home:'

export const isDriveRoot = (p: string) => /^[A-Za-z]:\\?$/.test(p)
const isUnc = (p: string) => p.startsWith('\\\\')

export function norm(input: string): string {
  let p = input.trim().replace(/^"|"$/g, '').replace(/\//g, '\\')
  if (!p || p.toLowerCase() === 'home' || p === HOME) return HOME
  if (/^[A-Za-z]:$/.test(p)) p += '\\'
  if (p.length > 3 && !isUnc(p)) p = p.replace(/\\+$/, '')
  if (/^[a-z]:/.test(p)) p = p[0].toUpperCase() + p.slice(1)
  return p
}

export const join = (dir: string, name: string) => (dir.endsWith('\\') ? dir + name : dir + '\\' + name)

export function parent(p: string): string {
  if (p === HOME || isDriveRoot(p)) return HOME
  if (isUnc(p) && p.split('\\').filter(Boolean).length <= 2) return HOME
  const i = p.lastIndexOf('\\')
  if (i < 0) return HOME
  const up = p.slice(0, i)
  return /^[A-Za-z]:$/.test(up) ? up + '\\' : up || HOME
}

export function base(p: string): string {
  if (p === HOME) return 'Home'
  if (isDriveRoot(p)) return p.slice(0, 2)
  return p.slice(p.lastIndexOf('\\') + 1)
}

export interface Crumb {
  label: string
  path: string
}

export function crumbs(p: string): Crumb[] {
  const out: Crumb[] = [{ label: 'Home', path: HOME }]
  if (p === HOME) return out
  if (isUnc(p)) {
    const parts = p.split('\\').filter(Boolean)
    let acc = '\\\\' + parts[0]
    for (let i = 1; i < parts.length; i++) {
      acc += '\\' + parts[i]
      out.push({ label: i === 1 ? `${parts[0]}\\${parts[1]}` : parts[i], path: acc })
    }
    return out
  }
  const parts = p.split('\\').filter(Boolean)
  let acc = ''
  parts.forEach((part, i) => {
    acc = i === 0 ? part + '\\' : join(acc, part)
    out.push({ label: part, path: acc })
  })
  return out
}

export const samePath = (a: string, b: string) => a.toLowerCase() === b.toLowerCase()
export const driveOf = (p: string) => p.slice(0, 2).toLowerCase()
