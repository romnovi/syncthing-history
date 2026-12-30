<script lang="ts">
  import { untrack } from 'svelte';
  import { getRecent, type RecentItem } from '../lib/client';
  import { byPeriod, day, fullTime, time } from '../lib/format';
  import { status } from '../lib/state.svelte';
  import FileRow from './FileRow.svelte';

  const { scope }: { scope: string } = $props();

  let items = $state.raw<RecentItem[]>([]);
  let next = $state<string | null>(null);
  let loading = $state(true);
  let error = $state('');
  /** Groups that were opened or closed. Of the others, only the newest is open. */
  const open = $state<Record<string, boolean>>({});
  let controller = new AbortController();

  const groups = $derived(byPeriod(items, (item) => item.time));

  /** Loads what follows, or all that is shown again. */
  async function load(again: boolean) {
    controller.abort();
    controller = new AbortController();
    const { signal } = controller;
    loading = true;
    error = '';
    try {
      let all = again ? [] : items;
      let before = again ? '' : next;
      do {
        const limit = all.length ? 1000 : 200;
        const page = await getRecent({ folder: scope, before: before ?? '', limit }, { signal });
        all = [...all, ...page.items];
        before = page.next;
      } while (before && all.length < items.length);
      items = all;
      next = before;
    } catch (reason) {
      if (signal.aborted) return;
      error = (reason as Error).message;
    }
    loading = false;
  }

  /** Loads more when the end of the list comes into view. */
  function end(node: HTMLElement) {
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting) && !loading) void load(false);
    });
    observer.observe(node);
    return () => observer.disconnect();
  }

  const isOpen = (name: string, i: number) => open[name] ?? i === 0;

  function toggled(name: string, group: HTMLDetailsElement) {
    open[name] = group.open;
    // Closing a long group from its middle would leave its header out of view.
    if (!group.open) group.scrollIntoView({ block: 'nearest' });
  }

  $effect(() => {
    void scope;
    untrack(() => load(true));
    return () => controller.abort();
  });

  // A new index replaces the list in one step, so that nothing moves.
  let generation = status.generation;
  $effect(() => {
    if (status.generation === generation) return;
    generation = status.generation;
    untrack(() => load(true));
  });
</script>

{#each groups as group, i (group.period)}
  <details open={isOpen(group.period, i)} ontoggle={(event) => toggled(group.period, event.currentTarget)}>
    <summary>
      <h2>{group.period}</h2>
      <!-- The last group may go on in what is not loaded yet. -->
      <span>{group.items.length}{next && i === groups.length - 1 ? '+' : ''}</span>
    </summary>
    {#if isOpen(group.period, i)}
      <ul>
        {#each group.items as item (`${item.folder}/${item.path}/${item.id ?? ''}`)}
          <FileRow
            folder={item.folder}
            path={item.path}
            added={item.change === 'added'}
            deleted={item.change === 'deleted'}
            detail={['today', 'yesterday'].includes(group.period) ? time(item.time) : day(item.time)}
            title={fullTime(item.time)}
            v={item.next ?? item.id ?? ''}
            from={(item.next && item.id) || 'none'}
          />
        {/each}
      </ul>
    {/if}
  </details>
{/each}

{#if error}
  <p class="notice error" role="alert">{error}</p>
{:else if next}
  {#key items}
    <p class="notice loading" {@attach end}>Loading…</p>
  {/key}
{:else if !items.length}
  <p class={['notice', { loading: loading || status.info?.scanning }]}>
    {loading || status.info?.scanning ? 'Loading…' : 'No files yet.'}
  </p>
{/if}
