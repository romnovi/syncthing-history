<script lang="ts">
  import { nextTheme, theme } from '../lib/state.svelte';

  const label = $derived(`Theme: ${theme.name}`);
</script>

<button class="theme" onclick={nextTheme} aria-label={label} title={label}>
  <svg viewBox="0 0 24 24" aria-hidden="true">
    {#if theme.name === 'light'}
      <circle cx="12" cy="12" r="4" />
      <path d="M12 3v2m0 14v2M3 12h2m14 0h2M5.6 5.6 7 7m10 10 1.4 1.4m0-12.8L17 7M7 17l-1.4 1.4" />
    {:else if theme.name === 'dark'}
      <path d="M20 14.5A8.5 8.5 0 0 1 9.5 4 8.5 8.5 0 1 0 20 14.5z" />
    {:else}
      <circle cx="12" cy="12" r="8" />
      <path class="solid" d="M12 4a8 8 0 0 1 0 16z" />
    {/if}
  </svg>
</button>
