import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  server: { host: '127.0.0.1', port: Number(process.env.CREWBIT_FRONTEND_PORT || 5173), strictPort: true, proxy: { '/api': process.env.CREWBIT_BACKEND_URL || 'http://127.0.0.1:8080', '/healthz': process.env.CREWBIT_BACKEND_URL || 'http://127.0.0.1:8080' } },
  build: { manifest: true },
  test: { include: ['src/**/*.test.ts'], environment: 'node' },
});
