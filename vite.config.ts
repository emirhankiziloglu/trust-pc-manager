import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**', '**/crates/**', '**/graft/**'] } },
  build: { rollupOptions: { input: ['index.html', 'shot.html', 'colors.html'] }, target: 'chrome120', chunkSizeWarningLimit: 900 },
  test: { include: ['src/**/*.test.ts'] },
});
