import '@fontsource-variable/schibsted-grotesk'
import '../../../shared/tokens.css'
import '../../../shared/base.css'
import './styles/index.css'
import { render } from 'solid-js/web'
import { App } from './App'
import { Mini } from './Mini'

// The mini monitor is this same page opened in a second, tiny window.
render(() => (location.hash === '#mini' ? <Mini /> : <App />), document.getElementById('root')!)
