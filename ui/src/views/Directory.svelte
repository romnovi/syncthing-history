<script lang="ts">
  import { getTree } from '../lib/client';
  import { count, day, fullTime } from '../lib/format';
  import { href, resource } from '../lib/state.svelte';
  import FileRow from './FileRow.svelte';

  const { folder, dir }: { folder: string; dir: string } = $props();

  const tree = resource((options) => getTree({ folder, path: dir }, options));
</script>

{#if tree.error}
  <p class="notice error" role="alert">{tree.error}</p>
{:else if tree.data}
  <ul>
    {#each tree.data.dirs as d (d.name)}
      <li>
        <a class="row" href={href({ scope: folder, dir: dir ? `${dir}/${d.name}` : d.name })}>
          <span class="main"><span class="name dir">{d.name}</span></span>
          <span class="detail">{count(d.files, 'file')}</span>
        </a>
      </li>
    {/each}
    {#each tree.data.files as f (f.path)}
      <FileRow
        folder={f.folder}
        path={f.path}
        location={false}
        deleted={f.state === 'deleted'}
        detail="{count(f.versions, 'version')}, {day(f.replaced)}"
        title={fullTime(f.replaced)}
      />
    {/each}
  </ul>
  {#if tree.data.truncated}
    <p class="notice">Only the first {count(tree.data.files.length, 'file')} are shown. Search to find others.</p>
  {:else if !tree.data.dirs.length && !tree.data.files.length}
    <p class="notice">No saved versions here.</p>
  {/if}
{/if}
