import { defineConfig } from 'vite'
import solid from 'vite-plugin-solid'

export default defineConfig({
  plugins: [solid()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    fs: { allow: ['../..'] },
    watch: { ignored: ['**/src-tauri/**'] },
  },
  build: { target: 'chrome120', outDir: 'dist', emptyOutDir: true },
})
