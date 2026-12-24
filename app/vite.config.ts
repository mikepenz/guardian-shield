import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  build: { target: 'safari17', outDir: mode === 'preview' ? 'dist-preview' : 'dist' },
}));
