import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**', '**/crates/**', '**/graft/**'] } },
  build: { target: 'chrome120', chunkSizeWarningLimit: 900 },
  test: { include: ['src/**/*.test.ts'] },
});
