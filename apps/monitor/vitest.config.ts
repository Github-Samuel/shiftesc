import { defineConfig } from 'vitest/config'

// The tests cover plain functions, so they need neither a browser nor the Solid plugin.
export default defineConfig({
  test: { environment: 'node', include: ['src/**/*.test.ts'] },
})
