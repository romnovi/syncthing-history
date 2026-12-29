<script lang="ts">
  import { untrack } from 'svelte';
  import { getRecent, type Recent, type RecentItem } from '../lib/client';
  import { byDay, fullTime, time } from '../lib/format';
  import { status } from '../lib/state.svelte';
  import FileRow from './FileRow.svelte';

  const { scope, deleted }: { scope: string; deleted: boolean } = $props();

  let items = $state.raw<RecentItem[]>([]);
  let next = $state<string | null>(null);
  let loading = $state(true);
  let error = $state('');
  let pages = 0;
  let controller = new AbortController();

  const days = $derived(byDay(items, (item) => item.replaced));

  async function load(first: boolean) {
    controller.abort();
    controller = new AbortController();
    const { signal } = controller;
    loading = true;
    error = '';
    let before = first ? '' : (next ?? '');
    try {
      let page: Recent;
      // The server checks a limited number of files per request, so a page of
      // deleted files can be empty although older ones exist.
      do {
        page = await getRecent({ folder: scope, before, deleted }, { signal });
        before = page.next ?? '';
      } while (page.items.length === 0 && page.next);
      items = first ? page.items : [...items, ...page.items];
      next = page.next;
      pages = first ? 1 : pages + 1;
    } catch (reason) {
      if (signal.aborted) return;
      error = (reason as Error).message;
    }
    loading = false;
  }

  $effect(() => {
    void [scope, deleted];
    untrack(() => load(true));
    return () => controller.abort();
  });

  // A new index reloads the list, unless that would throw away pages being read.
  let generation = status.generation;
  $effect(() => {
    if (status.generation === generation) return;
    generation = status.generation;
    if (pages <= 1) untrack(() => load(true));
  });
</script>

{#each days as group (group.day)}
  <h2>{group.day}</h2>
  <ul>
    {#each group.items as item (`${item.folder}/${item.path}/${item.id}`)}
      <FileRow
        folder={item.folder}
        path={item.path}
        deleted={item.change === 'deleted'}
        detail={time(item.replaced)}
        title={fullTime(item.replaced)}
        v={item.next ?? item.id}
        from={item.next ? item.id : 'none'}
      />
    {/each}
  </ul>
{/each}

{#if error}
  <p class="notice error" role="alert">{error}</p>
{:else if loading || (!items.length && status.info?.scanning)}
  <p class="notice loading">Loading…</p>
{:else if !items.length}
  <p class="notice">
    {deleted ? 'No deleted files with saved versions.' : 'No saved versions yet. They appear after another device changes or deletes a file.'}
  </p>
{:else if next}
  <button class="more" onclick={() => load(false)}>Show older</button>
{/if}
