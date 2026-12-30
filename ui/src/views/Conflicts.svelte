<script lang="ts">
  import { listConflicts } from '../lib/client';
  import { count, day, fullTime, winnerOf } from '../lib/format';
  import { resource } from '../lib/state.svelte';
  import FileRow from './FileRow.svelte';

  const { scope }: { scope: string } = $props();

  const result = resource((options) => listConflicts({ folder: scope }, options));
</script>

{#if result.error}
  <p class="notice error" role="alert">{result.error}</p>
{:else if result.data}
  {#if result.data.conflicts.length}
    <p class="hint about">
      Two devices changed the same file before they had synced. Syncthing keeps one change in the file, and the other in a
      conflict copy next to it. Open a conflict to compare them.
    </p>
  {/if}
  <ul>
    {#each result.data.conflicts as c (`${c.folder}/${c.path}/${c.version}`)}
      <FileRow
        folder={c.folder}
        path={c.path}
        deleted={c.state === 'deleted'}
        excerpt={[winnerOf(c.winner)]}
        detail={day(c.changed)}
        title={fullTime(c.changed)}
        v={c.version}
      />
    {:else}
      <li class="notice">No conflicts.</li>
    {/each}
  </ul>
  {#if result.data.truncated}
    <p class="notice">Only the latest {count(result.data.conflicts.length, 'conflict')} are shown.</p>
  {/if}
{/if}
