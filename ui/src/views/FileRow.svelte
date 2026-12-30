<script lang="ts">
  import { count, mark, splitPath } from '../lib/format';
  import { href, route } from '../lib/state.svelte';

  interface Props {
    folder: string;
    path: string;
    /** Show where the file is, not just its name. */
    location?: boolean;
    added?: boolean;
    deleted?: boolean;
    /** How many conflicts this row stands for. */
    conflicts?: number;
    /** Something about an old version, not about the current file. */
    old?: boolean;
    /** A search whose words are marked in the path. */
    q?: string;
    /** Text from the file. Every second part is marked. */
    excerpt?: string[];
    detail: string;
    title?: string;
    /** Opens one particular change instead of the latest. */
    v?: string;
    from?: string;
    line?: string;
  }
  const {
    folder, path, location = true, added = false, deleted = false, conflicts = 0, old = false, q = '', excerpt, detail, title,
    v = '', from = '', line = '',
  }: Props = $props();

  const parts = $derived(splitPath(path));
  const dir = $derived(parts[0].slice(0, -1));
  const root = $derived(route.scope ? '' : folder);
  const open = $derived(route.folder === folder && route.path === path && (!v || (route.v === v && route.from === from)));
</script>

{#snippet marked(parts: string[])}
  {#each parts as part, i (i)}{#if i % 2}<mark>{part}</mark>{:else}{part}{/if}{/each}
{/snippet}

{#snippet conflict()}
  <span class="badge conflict">{conflicts > 1 ? count(conflicts, 'conflict') : 'conflict'}</span>
{/snippet}

<li>
  <a class="row" href={href({ folder, path, v, from, line })} aria-current={open ? 'true' : undefined}>
    <span class="main">
      <span class={['name', { deleted }]}>{@render marked(mark(parts[1], q))}</span>
      {#if location && (root || dir)}
        <span class="where">{root}{root && dir ? ' / ' : ''}{@render marked(mark(dir, q))}</span>
      {/if}
      {#if excerpt}<span class="where excerpt">{@render marked(excerpt)}</span>{/if}
      <!-- Below a name that is alone, so that there is more room for it. -->
      {#if conflicts && !location}<span>{@render conflict()}</span>{/if}
    </span>
    {#if added}<span class="badge added">added</span>{/if}
    {#if deleted}<span class="badge">deleted</span>{/if}
    {#if conflicts && location}{@render conflict()}{/if}
    {#if old}<span class="badge old">old version</span>{/if}
    <span class="detail" {title}>{detail}</span>
  </a>
</li>
