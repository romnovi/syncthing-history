<script lang="ts">
  import { replaceRoute, route } from '../lib/state.svelte';
  import NameSearch from './NameSearch.svelte';
  import TextSearch from './TextSearch.svelte';

  const { q, scope }: { q: string; scope: string } = $props();
</script>

<label class="inside">
  <input
    type="checkbox"
    checked={!!route.inside}
    onchange={(event) => replaceRoute({ inside: event.currentTarget.checked ? '1' : '' })}
  />
  Search inside files and old versions
</label>

{#if route.inside}
  {#key `${q}\n${scope}`}
    <TextSearch {q} {scope} />
  {/key}
{:else}
  <NameSearch {q} {scope} />
{/if}
