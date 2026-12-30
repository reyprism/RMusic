import { createRoot } from 'react-dom/client'
import { PlayerStore } from './player.mjs'
import { PlayerContext } from './shared.jsx'
import App from './App.jsx'

const player = new PlayerStore()
createRoot(document.getElementById('app')).render(
  <PlayerContext.Provider value={player}>
    <App />
  </PlayerContext.Provider>,
)
