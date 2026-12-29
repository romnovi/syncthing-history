<script lang="ts">
  import { searchFiles } from '../lib/client';
  import { count, day, fullTime } from '../lib/format';
  import { resource } from '../lib/state.svelte';
  import FileRow from './FileRow.svelte';

  const { q, scope }: { q: string; scope: string } = $props();

  const result = resource((options) => searchFiles({ q, folder: scope }, options));
</script>

{#if result.error}
  <p class="notice error" role="alert">{result.error}</p>
{:else if result.data}
  <ul>
    {#each result.data.files as f (`${f.folder}/${f.path}`)}
      <FileRow
        folder={f.folder}
        path={f.path}
        deleted={f.state === 'deleted'}
        detail="{count(f.versions, 'version')}, {day(f.replaced)}"
        title={fullTime(f.replaced)}
      />
    {:else}
      <li class="notice">No files with saved versions match “{q}”.</li>
    {/each}
  </ul>
  {#if result.data.truncated}
    <p class="notice">Only the first {result.data.files.length} matches are shown.</p>
  {/if}
{/if}
