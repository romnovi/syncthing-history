<script lang="ts">
  import { getDirectory } from '../lib/client';
  import { count, fullTime, groupCopies, versionsOf } from '../lib/format';
  import { href, layout, resource } from '../lib/state.svelte';
  import FileRow from './FileRow.svelte';

  const { folder, dir }: { folder: string; dir: string } = $props();

  const content = resource((options) => getDirectory({ folder, path: dir, deleted: layout.deleted }, options));
  const files = $derived.by(() => {
    const all = content.data?.files ?? [];
    return layout.grouped ? groupCopies(all) : all.map((file) => ({ file, copies: 0 }));
  });
</script>

{#if content.error}
  <p class="notice error" role="alert">{content.error}</p>
{:else if content.data}
  <ul>
    {#each content.data.dirs as d (d.name)}
      <li>
        <a class="row" href={href({ scope: folder, dir: dir ? `${dir}/${d.name}` : d.name })}>
          <span class="main"><span class="name dir">{d.name}</span></span>
          <span class="detail">{count(d.files, 'file')}</span>
        </a>
      </li>
    {/each}
    {#each files as { file: f, copies } (f.path)}
      <FileRow
        folder={f.folder}
        path={f.path}
        location={false}
        deleted={f.state === 'deleted'}
        conflicts={copies || (f.conflict_of ? 1 : 0)}
        detail={versionsOf(f)}
        title={fullTime(f.changed)}
      />
    {/each}
  </ul>
  {#if content.data.truncated}
    <p class="notice">Only the first {count(content.data.files.length, 'file')} are shown. Search to find others.</p>
  {:else if !content.data.dirs.length && !content.data.files.length}
    <p class="notice">No files here.</p>
  {/if}
{/if}
