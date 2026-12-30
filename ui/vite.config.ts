import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig, type Plugin } from 'vite';

/** Loads the demo's stand-in for the server before the app. */
const demo: Plugin = {
  name: 'demo',
  apply: (_, { mode }) => mode === 'demo',
  transformIndexHtml: {
    order: 'pre',
    handler: () => [{ tag: 'script', attrs: { type: 'module', src: '/src/demo.ts' }, injectTo: 'head' }],
  },
};

export default defineConfig({
  plugins: [svelte(), demo],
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
