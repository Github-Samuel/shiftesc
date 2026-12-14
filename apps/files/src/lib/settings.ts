import { createStore } from 'solid-js/store'

export interface Settings {
  showHidden: boolean
  folderSizes: boolean
  theme: 'system' | 'dark' | 'light'
  preview: boolean
  sidebar: boolean
  view: 'list' | 'grid'
  pins: string[]
}

export const [settings, setSettings] = createStore<Settings>({
  showHidden: false,
  folderSizes: true,
  theme: 'system',
  preview: false,
  sidebar: true,
  view: 'list',
  pins: [],
})
