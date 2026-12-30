<script lang="ts">
  import { compareVersions, type TextInfo } from '../lib/client';
  import { gaps, sideBySide, unified, type Cell } from '../lib/diff';
  import { bytes, count, mark, words } from '../lib/format';
  import { layout, resource, route, setLayout } from '../lib/state.svelte';

  interface Props {
    folder: string;
    path: string;
    /** The older version; empty shows the content of `b` alone. */
    a: string;
    b: string;
  }
  const { folder, path, a, b }: Props = $props();

  let whole = $state(false);

  const result = resource((options) =>
    compareVersions({ folder, path, a: a === b ? '' : a, b, whole }, options),
  );
  const data = $derived(result.data);
  const text = $derived(data?.kind === 'text' ? data : null);
  const hidden = $derived(text ? gaps(text.hunks, text.lines) : []);
  const split = $derived(layout.split && !!a);

  /** While searching inside files, the words are marked here too. */
  const q = $derived(route.inside ? route.q : '');
  let table = $state<HTMLElement>();
  let scrolled = false;

  // Shows the line that was found, but only once: a rescan must not move the page.
  $effect(() => {
    if (!table || !q || scrolled) return;
    scrolled = true;
    const all = words(q);
    const row = [...table.querySelectorAll('tr')].find((tr) => {
      const line = tr.textContent.toLowerCase();
      return all.every((word) => line.includes(word));
    });
    if (row && row.getBoundingClientRect().bottom > innerHeight) row.scrollIntoView({ block: 'center' });
  });

  const CLASSES = { ' ': '', '-': 'del', '+': 'add' };
  const cellClass = (cell: Cell | null) => (cell ? CLASSES[cell.op] : 'none');

  /** Differences that the lines themselves do not show. */
  function notes(from: TextInfo, to: TextInfo): string[] {
    const out: string[] = [];
    if (from.encoding !== to.encoding) out.push(`Encoding changed from ${from.encoding} to ${to.encoding}.`);
    else if (to.encoding !== 'UTF-8') out.push(`Encoding: ${to.encoding}.`);
    const endings = [from.line_endings, to.line_endings];
    if (endings[0] !== endings[1] && !endings.includes('none')) {
      out.push(`Line endings changed from ${endings[0]} to ${endings[1]}.`);
    }
    // An empty file has no final newline to speak of.
    if (from.final_newline !== to.final_newline && !endings.every((e) => e === 'none')) {
      out.push(`Final newline ${to.final_newline ? 'added' : 'removed'}.`);
    }
    return out;
  }
</script>

{#snippet found(text: string)}
  {#each mark(text, q) as part, i (i)}{#if i % 2}<mark class="found">{part}</mark>{:else}{part}{/if}{/each}
{/snippet}

{#snippet content(parts: string[])}
  {#each parts as part, i (i)}{#if i % 2}<mark>{@render found(part)}</mark>{:else}{@render found(part)}{/if}{/each}
{/snippet}

{#snippet side(cell: Cell | null)}
  <td class={['num', cellClass(cell)]}>{cell?.line ?? ''}</td>
  <td class={['code', cellClass(cell)]}>{#if cell}{@render content(cell.parts)}{/if}</td>
{/snippet}

{#snippet gap(lines: number)}
  {#if lines > 0}
    <tr class="gap">
      <td colspan="4">
        {#if text?.whole_fits}
          <button onclick={() => (whole = true)}>{count(lines, 'unchanged line')}</button>
        {:else}
          <span>{count(lines, 'unchanged line')}</span>
        {/if}
      </td>
    </tr>
  {/if}
{/snippet}

{#if result.error}
  <p class="notice error" role="alert">{result.error}</p>
{:else if !data}
  <p class="notice loading">Loading…</p>
{:else if data.kind === 'too_large'}
  <p class="notice">This file is larger than {bytes(data.limit)}, so it is not compared here. You can download it.</p>
{:else if data.kind === 'binary'}
  <p class="notice">
    {#if !a}This is not a text file, so it cannot be shown here. You can download it.
    {:else if data.identical}The two versions are identical.
    {:else}The versions differ, but this is not a text file, so the changes cannot be shown. You can download both.{/if}
  </p>
{:else if text}
  <div class="bar">
    {#if a}
      <span><span class="plus">+{text.added}</span> <span class="minus">−{text.removed}</span></span>
      {#if whole}<button onclick={() => (whole = false)}>Show only changes</button>{/if}
      <fieldset class="switch">
        <legend class="hidden">Layout</legend>
        <label><input type="radio" name="layout" checked={!layout.split} onchange={() => setLayout(false)} />Unified</label>
        <label><input type="radio" name="layout" checked={layout.split} onchange={() => setLayout(true)} />Side by side</label>
      </fieldset>
    {:else}
      <span>{count(text.lines, 'line')}</span>
    {/if}
  </div>
  {#each notes(text.a, text.b) as note (note)}<p class="hint">{note}</p>{/each}

  {#if a && text.identical}
    <p class="notice">The two versions are identical.</p>
  {:else if !text.hunks.length}
    <p class="notice">{a ? 'No lines changed.' : 'The file is empty.'}</p>
  {:else}
    <table class={['diff', { split }]} bind:this={table}>
      <colgroup>
        <col class="num" />{#if split}<col /><col class="num" /><col />{:else if a}<col class="num" /><col class="sign" /><col />{:else}<col />{/if}
      </colgroup>
      <tbody>
        {#each text.hunks as hunk, i (i)}
          {@render gap(hidden[i]!)}
          {#if split}
            {#each sideBySide(hunk) as [left, right], row (row)}
              <tr>{@render side(left)}{@render side(right)}</tr>
            {/each}
          {:else}
            {#each unified(hunk) as line, row (row)}
              <tr class={{ del: line.op === '-', add: line.op === '+' }}>
                {#if a}<td class="num">{line.a ?? ''}</td>{/if}
                <td class="num">{line.b ?? ''}</td>
                {#if a}<td class="sign">{line.op === '-' ? '−' : line.op}</td>{/if}
                <td class="code">{@render content(line.parts)}</td>
              </tr>
            {/each}
          {/if}
        {/each}
        {#if !text.truncated}{@render gap(hidden.at(-1)!)}{/if}
      </tbody>
    </table>
    {#if text.truncated}
      <p class="notice">Only the first part is shown, because the text is very long. Download the file to see all of it.</p>
    {/if}
  {/if}
{/if}
