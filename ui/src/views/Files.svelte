<script lang="ts">
  import { bytes, count } from '../lib/format';
  import { groupConflicts, href, layout, showDeleted, status } from '../lib/state.svelte';
  import Directory from './Directory.svelte';

  const { scope, dir }: { scope: string; dir: string } = $props();

  const folder = $derived(scope || (status.info?.folders.length === 1 ? status.info.folders[0]!.name : ''));
  const conflicts = $derived(status.info?.folders.find((f) => f.name === folder)?.conflicts);
  const crumbs = $derived(dir ? dir.split('/') : []);
</script>

{#if !folder}
  <ul>
    {#each status.info?.folders ?? [] as f (f.name)}
      <li>
        <a class="row" href={href({ scope: f.name, dir: '' })}>
          <span class="main"><span class="name dir">{f.name}</span></span>
          <span class="detail">{count(f.versions, 'version')}, {bytes(f.bytes)}</span>
        </a>
      </li>
    {:else}
      <li class="notice">{status.info?.scanning ?? true ? 'Loading…' : 'No Syncthing folders found.'}</li>
    {/each}
  </ul>
{:else}
  <nav class="crumbs" aria-label="Directory">
    <a href={href({ scope: folder, dir: '' })}>{folder}</a>
    {#each crumbs as name, i (i)}
      <span aria-hidden="true">/</span>
      <a href={href({ scope: folder, dir: crumbs.slice(0, i + 1).join('/') })}>{name}</a>
    {/each}
  </nav>
  {#key `${folder}\n${dir}`}
    <Directory {folder} {dir} />
  {/key}
  <div class="bottom">
    <label class="option">
      <input type="checkbox" checked={layout.deleted} onchange={(event) => showDeleted(event.currentTarget.checked)} />
      Show deleted files
    </label>
    {#if conflicts}
      <label class="option">
        <input type="checkbox" checked={layout.grouped} onchange={(event) => groupConflicts(event.currentTarget.checked)} />
        Group conflicts
      </label>
    {/if}
  </div>
{/if}
