<script lang="ts">
  import type { Change } from '../lib/client';
  import { day, fullTime, time } from '../lib/format';
  import { near } from '../lib/near';
  import FileRow from './FileRow.svelte';

  const { items, period }: { items: Change[]; period: string } = $props();

  /** Thousands of rows take a moment to create, so there are more only when scrolling. */
  const STEP = 100;
  let shown = $state(STEP);
</script>

<ul>
  {#each items.slice(0, shown) as item (`${item.folder}/${item.path}/${item.from ?? item.to}`)}
    <FileRow
      folder={item.folder}
      path={item.path}
      added={item.kind === 'added'}
      deleted={item.kind === 'deleted'}
      conflicts={item.kind === 'conflict' ? 1 : 0}
      detail={['today', 'yesterday'].includes(period) ? time(item.time) : day(item.time)}
      title={fullTime(item.time)}
      v={item.to ?? item.from ?? ''}
      from={item.kind === 'conflict' ? '' : (item.to && item.from) || 'none'}
    />
  {/each}
  {#if shown < items.length}
    {#key shown}
      <li class="rest" aria-hidden="true" {@attach near(() => (shown += STEP))}></li>
    {/key}
  {/if}
</ul>
