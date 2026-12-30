<script lang="ts">
  import { findMatches, type Match } from '../lib/client';
  import { count, mark } from '../lib/format';
  import FileRow from './FileRow.svelte';

  const { q, scope }: { q: string; scope: string } = $props();

  const LIMIT = 100;

  let matches = $state.raw<Match[]>([]);
  let progress = $state.raw({ searched: 0, total: 0 });
  let running = $state(true);
  let error = $state('');

  /** The server searches a portion per request, and stops when nobody asks for the next. */
  async function run(signal: AbortSignal) {
    let cursor = '';
    try {
      do {
        const portion = await findMatches({ q, folder: scope, cursor }, { signal });
        matches = [...matches, ...portion.matches];
        progress = portion;
        cursor = portion.next ?? '';
      } while (cursor && matches.length < LIMIT);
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
  {#each matches as m, i (i)}
    <FileRow
      folder={m.folder}
      path={m.path}
      excerpt={mark(m.text, q)}
      old={m.version !== 'live' && m.state !== 'deleted'}
      deleted={m.state === 'deleted'}
      conflicts={m.conflict && m.state !== 'deleted' ? 1 : 0}
      detail="line {m.line.toLocaleString('en')}"
      v={m.version}
      from="none"
      line={String(m.line)}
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
{:else if matches.length >= LIMIT}
  <p class="notice">Only the first {matches.length} files are shown. Add a word to find fewer.</p>
{:else if !matches.length}
  <p class="notice">No text file or old version contains “{q}”.</p>
{/if}
