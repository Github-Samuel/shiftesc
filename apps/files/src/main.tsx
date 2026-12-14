import '@fontsource-variable/schibsted-grotesk'
import '../../../shared/tokens.css'
import '../../../shared/base.css'
import './app.css'
import { render } from 'solid-js/web'
import { App } from './App'

render(() => <App />, document.getElementById('root')!)

if (import.meta.env.DEV) {
  // Handles for poking at the app from DevTools while developing.
  Promise.all([import('./lib/store'), import('./lib/actions'), import('./lib/settings'), import('./lib/ipc')]).then(
    ([store, actions, settings, ipc]) => Object.assign(window, { helm: { ...store, ...actions, ...settings, ...ipc } }),
  )
}
