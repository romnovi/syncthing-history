<script lang="ts">
  import { untrack } from 'svelte';
  import { getDiff, getText, type TextInfo } from '../lib/client';
  import { gaps, sideBySide, unchanged, unified, type Cell } from '../lib/diff';
  import { bytes, count, mark, words } from '../lib/format';
  import { layout, resource, route, setLayout } from '../lib/state.svelte';

  interface Props {
    folder: string;
    path: string;
    /** The older version; empty shows the text of `to` alone. */
    from: string;
    to: string;
  }
  const { folder, path, from, to }: Props = $props();

  let whole = $state(false);
  /** Of large files, only the first part is compared until this is asked for. */
  let large = $state(false);

  const result = resource((options) =>
    from
      ? getDiff({ folder, path, from, to, unchanged: whole, large }, options)
      : getText({ folder, path, version: to, line: Number(route.line) }, options).then(unchanged),
  );
  const data = $derived(result.data);
  const text = $derived(data?.kind === 'text' ? data : null);
  const hidden = $derived(text ? gaps(text.hunks, text.lines) : []);
  const split = $derived(layout.split && !!from);
  let part = $state.raw<typeof data>(null);
  function compareAll() {
    part = data;
    large = true;
  }

  /** While searching inside files, the words are marked here too. */
  const q = $derived(route.inside ? route.q : '');
  let table = $state<HTMLElement>();
  /** The numbers at the start of a row, which are the same after more rows were added. */
  const numbers = (row: Element) => [...row.querySelectorAll('.num')].map((cell) => cell.textContent).join();
  const findRow = (wanted: string) => [...(table?.querySelectorAll('tr') ?? [])].find((row) => numbers(row) === wanted);

  /** The first row with all words that are searched. */
  const findWords = () => {
    const all = words(q);
    return [...(table?.querySelectorAll('tr') ?? [])].find((row) => {
      const line = row.textContent.toLowerCase();
      return all.every((word) => line.includes(word));
    });
  };

  // Shows the line that was found, but only once: a rescan must not move the page.
  let shown = false;
  $effect(() => {
    if (!table || shown) return;
    shown = true;
    const row = route.line ? findRow(route.line) : q && findWords();
    if (!row) return;
    const [line, area] = [row.getBoundingClientRect(), row.closest('main')!.getBoundingClientRect()];
    if (line.top < area.top || line.bottom > area.bottom) row.scrollIntoView({ block: 'center' });
  });

  /** The row next to the unchanged lines that were expanded. It must not move. */
  let fixed = '';
  let top = 0;
  function showAll(event: Event & { currentTarget: HTMLElement }) {
    const gap = event.currentTarget.closest('tr')!;
    fixed = numbers(gap.nextElementSibling ?? gap.previousElementSibling!);
    whole = true;
  }
  const position = () => (fixed ? findRow(fixed)?.getBoundingClientRect().top : undefined);
  // Measured just before and after each change of the page, as it may be scrolled in between.
  $effect.pre(() => {
    void [data, whole];
    top = untrack(position) ?? 0;
  });
  $effect(() => {
    void [data, whole];
    const now = untrack(position);
    if (now !== undefined) table!.closest('main')!.scrollTop += now - top;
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
    if (!text?.limit && from.final_newline !== to.final_newline && !endings.every((e) => e === 'none')) {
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
        {#if text?.unchanged_fits}
          <button onclick={showAll}>{count(lines, 'unchanged line')}</button>
        {:else}
          <span>{count(lines, from ? 'unchanged line' : 'more line')}</span>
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
    {#if !from}This is not a text file, so it cannot be shown here. You can download it.
    {:else if data.identical}The two versions are identical.
    {:else}The versions differ, but this is not a text file, so the changes cannot be shown. You can download both.{/if}
  </p>
{:else if text}
  <div class="bar">
    {#if from}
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
  {#if text.limit}
    <p class="hint">
      {#if !from}Only the first {bytes(text.limit)} of this file are shown. You can download it.
      {:else}
        Only the first {bytes(text.limit)} of each version are compared.
        {#if !large}<button onclick={compareAll}>Compare all</button>{:else if data === part}Comparing all…{/if}
      {/if}
    </p>
  {/if}
  {#each notes(text.from, text.to) as note (note)}<p class="hint">{note}</p>{/each}

  {#if from && text.identical}
    <p class="notice">The two versions are identical.</p>
  {:else if !text.hunks.length}
    <p class="notice">{from ? `No lines changed${text.limit ? ' in this part' : ''}.` : 'The file is empty.'}</p>
  {:else}
    <table class={['diff', { split }]} style:--digits={String(text.lines + text.removed).length} bind:this={table}>
      <colgroup>
        <col class="num" />{#if split}<col /><col class="num" /><col />{:else if from}<col class="num" /><col class="sign" /><col />{:else}<col />{/if}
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
                {#if from}<td class="num">{line.a ?? ''}</td>{/if}
                <td class="num">{line.b ?? ''}</td>
                {#if from}<td class="sign">{line.op === '-' ? '−' : line.op}</td>{/if}
                <td class="code">{@render content(line.parts)}</td>
              </tr>
            {/each}
          {/if}
        {/each}
        {#if !text.truncated}{@render gap(hidden.at(-1)!)}{/if}
      </tbody>
    </table>
    {#if text.truncated}
      <p class="notice">Only a part is shown, because the text is very long. Download the file to see all of it.</p>
    {/if}
  {/if}
{/if}
