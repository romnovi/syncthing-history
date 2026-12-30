<script lang="ts">
  import { splitPath } from '../lib/format';
  import { href, route } from '../lib/state.svelte';

  interface Props {
    folder: string;
    path: string;
    /** Show where the file is, not just its name. */
    location?: boolean;
    added?: boolean;
    deleted?: boolean;
    detail: string;
    title?: string;
    /** Opens one particular change instead of the latest. */
    v?: string;
    from?: string;
  }
  const { folder, path, location = true, added = false, deleted = false, detail, title, v = '', from = '' }: Props =
    $props();

  const parts = $derived(splitPath(path));
  const where = $derived([route.scope ? '' : folder, parts[0].slice(0, -1)].filter(Boolean).join(' / '));
  const open = $derived(route.folder === folder && route.path === path && (!v || (route.v === v && route.from === from)));
</script>

<li>
  <a class="row" href={href({ folder, path, v, from })} aria-current={open ? 'true' : undefined}>
    <span class="main">
      <span class={['name', { deleted }]}>{parts[1]}</span>
      {#if location && where}<span class="where">{where}</span>{/if}
    </span>
    {#if added}<span class="badge added">added</span>{/if}
    {#if deleted}<span class="badge">deleted</span>{/if}
    <span class="detail" {title}>{detail}</span>
  </a>
</li>
