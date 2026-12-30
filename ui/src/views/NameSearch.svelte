<script lang="ts">
  import { findFiles } from '../lib/client';
  import { fullTime, versionsOf } from '../lib/format';
  import { resource } from '../lib/state.svelte';
  import FileRow from './FileRow.svelte';

  const { q, scope }: { q: string; scope: string } = $props();

  const result = resource((options) => findFiles({ q, folder: scope }, options));
</script>

{#if result.error}
  <p class="notice error" role="alert">{result.error}</p>
{:else if result.data}
  <ul>
    {#each result.data.files as f (`${f.folder}/${f.path}`)}
      <FileRow
        folder={f.folder}
        path={f.path}
        {q}
        deleted={f.state === 'deleted'}
        conflicts={f.conflict_of ? 1 : 0}
        detail={versionsOf(f)}
        title={fullTime(f.changed)}
      />
    {:else}
      <li class="notice">No file names match “{q}”.</li>
    {/each}
  </ul>
  {#if result.data.truncated}
    <p class="notice">Only the first {result.data.files.length} matches are shown.</p>
  {/if}
{/if}
