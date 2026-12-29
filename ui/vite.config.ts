import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [svelte()],
  // Relative URLs, so the app works under any path of a reverse proxy.
  base: './',
  build: {
    // The server's content security policy does not allow data: URLs.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    // Licences of the bundled packages, which must be shipped with them.
    license: { fileName: 'licenses.md' },
  },
  server: {
    proxy: { '/api': 'http://127.0.0.1:8080' },
  },
});
