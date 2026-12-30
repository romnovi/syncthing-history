<script lang="ts">
  import { searchText, type TextMatch } from '../lib/client';
  import { count, mark } from '../lib/format';
  import FileRow from './FileRow.svelte';

  const { q, scope }: { q: string; scope: string } = $props();

  const LIMIT = 100;

  let files = $state.raw<TextMatch[]>([]);
  let progress = $state.raw({ searched: 0, total: 0 });
  let running = $state(true);
  let error = $state('');

  /** The server searches a portion per request, and stops when nobody asks for the next. */
  async function run(signal: AbortSignal) {
    let after = '';
    try {
      do {
        const portion = await searchText({ q, folder: scope, after }, { signal });
        files = [...files, ...portion.files];
        progress = portion;
        after = portion.next ?? '';
      } while (after && files.length < LIMIT);
    } catch (reason) {
      if (signal.aborted) return;
      error = (reason as Error).message;
    }
    running = false;
  }

  $effect(() => {
    const controller = new AbortController();
    void run(controller.signal);
    return () => controller.abort();
  });
</script>

<ul>
  {#each files as f, i (i)}
    <FileRow
      folder={f.folder}
      path={f.path}
      excerpt={mark(f.text, q)}
      old={f.id !== 'live' && f.state !== 'deleted'}
      deleted={f.state === 'deleted'}
      detail="line {f.line.toLocaleString('en')}"
      v={f.id}
      from="none"
      line={String(f.line)}
    />
  {/each}
</ul>
{#if error}
  <p class="notice error" role="alert">{error}</p>
{:else if running}
  <p class="progress">
    <progress max={progress.total || 1} value={progress.searched} aria-label="Searching inside files"></progress>
    {progress.searched.toLocaleString('en')} of {count(progress.total, 'file')} searched
  </p>
{:else if files.length >= LIMIT}
  <p class="notice">Only the first {files.length} files are shown. Add a word to find fewer.</p>
{:else if !files.length}
  <p class="notice">No text file or old version contains “{q}”.</p>
{/if}
