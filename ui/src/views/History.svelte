<script lang="ts">
  import { getDownloadContentUrl, listVersions } from '../lib/client';
  import { bytes, count, day, fullTime, isPicture, splitPath, time, winnerOf } from '../lib/format';
  import { href, replaceRoute, resource, route } from '../lib/state.svelte';
  import Compare from './Compare.svelte';
  import Picture from './Picture.svelte';

  const { folder, path }: { folder: string; path: string } = $props();

  interface Entry {
    /** Version id for the API. */
    id: string;
    title: string;
    detail: string;
    /** The exact time, for a tooltip. */
    exact: string;
    size: number;
  }

  const history = resource((options) => listVersions({ folder, path }, options));
  const parts = $derived(splitPath(path));
  const deleted = $derived(history.data?.state === 'deleted');
  /** Set if this file is such a copy itself. */
  const conflictOf = $derived(history.data?.conflict_of);
  const when = (unix: number) => `${day(unix)}, ${time(unix)}`;

  /** The current file and all saved versions, newest first. */
  const entries = $derived.by<Entry[]>(() => {
    if (!history.data) return [];
    const { live, versions } = history.data;
    const saved = versions.map((v, i) => {
      const gone = i === 0 && deleted;
      const end = `${gone ? 'Deleted' : 'Replaced'} ${when(v.replaced)}`;
      // A trash can does not keep when a file was written.
      if (v.written === null) return { id: v.id, title: end, detail: '', exact: fullTime(v.replaced), size: v.size };
      const title = `Written ${when(v.written)}`;
      return { id: v.id, title, detail: gone ? end : '', exact: fullTime(v.written), size: v.size };
    });
    if (!live) return saved;
    const current = { id: 'live', title: 'Current file', detail: `Written ${when(live.written)}` };
    return [{ ...current, exact: fullTime(live.written), size: live.size }, ...saved];
  });

  /** What other devices wrote at the same time. */
  const copies = $derived<Entry[]>(
    (history.data?.conflicts ?? []).map(({ id, written, size }) => {
      return { id, title: 'Conflict copy', detail: `Written ${when(written)}`, exact: fullTime(written), size };
    }),
  );
  const all = $derived([...copies, ...entries]);
  /** Set if a conflict copy is selected. */
  const conflict = $derived(history.data?.conflicts.find((c) => c.id === selected?.id));

  // Without a choice in the URL, show the latest change.
  const selected = $derived(all.find((e) => e.id === route.v) ?? entries[0] ?? copies[0]);
  const missing = $derived(route.v !== '' && all.length > 0 && selected?.id !== route.v);
  /**
   * Compared with the version before it, unless something else was chosen. A conflict
   * copy is compared with the current file, or the last one there was.
   */
  const from = $derived.by(() => {
    if (route.from === 'none' || isPicture(path)) return '';
    const chosen = all.find((e) => e.id === route.from && e !== selected);
    const usual = conflict ? entries[0] : entries[entries.indexOf(selected!) + 1];
    return (chosen ?? usual)?.id ?? '';
  });

  /** Several conflict copies differ only in their time. */
  const label = (entry: Entry) => (copies.includes(entry) ? `${entry.title}, ${entry.detail.toLowerCase()}` : entry.title);

  const download = (id: string) => getDownloadContentUrl({ folder, path, version: id });

  /**
   * The current file keeps its id when it changes, but browsers only load a picture again
   * if its address is another one. The server ignores `state`.
   */
  const picture = ({ id, exact, size }: Entry) => `${download(id)}&state=${encodeURIComponent(`${exact} ${size}`)}`;

  /** Size change compared with the version before it, which is next in the list. */
  function growth(size: number, older: Entry | undefined): string {
    if (!older) return '';
    const diff = size - older.size;
    return diff === 0 ? 'same size' : `${diff > 0 ? '+' : '−'}${bytes(Math.abs(diff))}`;
  }
</script>

{#snippet version(entry: Entry, older: Entry | undefined)}
  <a href={href({ v: entry.id, from: '', line: '' })} aria-current={entry === selected && !missing ? 'true' : undefined}>
    <strong title={entry.exact}>{entry.title}</strong>
    {#if entry.detail}<span>{entry.detail}</span>{/if}
    <span class="size">{bytes(entry.size)} <small>{growth(entry.size, older)}</small></span>
  </a>
{/snippet}

<header>
  <a class="back" href={route.v ? href({ v: '', from: '', line: '' }) : href({ folder: '', path: '' })}>
    {route.v ? 'All versions' : 'Back to list'}
  </a>
  <h1>{parts[1]}</h1>
  <p class="where">{[folder, parts[0].slice(0, -1)].filter(Boolean).join(' / ')}</p>
  {#if conflictOf}
    <p class="hint">
      This is a conflict copy.
      <a href={href({ path: conflictOf.path, v: conflictOf.version, from: '', line: '' })}>
        Compare it with {splitPath(conflictOf.path)[1]}
      </a>
    </p>
  {/if}
</header>

{#if history.error}
  <p class="notice error" role="alert">{history.error}</p>
{:else if history.data}
  <div class={['history', { viewing: route.v }]}>
    <section class="versions" aria-label="Versions">
      <p class="summary">
        {history.data.added === null
          ? count(history.data.versions.length, 'saved version')
          : `Added ${when(history.data.added)}`}{copies.length
          ? `, ${count(copies.length, 'conflict copy', 'conflict copies')}`
          : ''}{deleted ? ', file deleted' : ''}
      </p>
      {#if history.data.state === 'unknown'}
        <p class="hint">The current file is not shown. Either the synced folder cannot be read, or Syncthing ignores this file.</p>
      {/if}
      {#if copies.length}
        <ul class="timeline copies" aria-label="Conflict copies">
          {#each copies as copy (copy.id)}
            <li>{@render version(copy, entries[0])}</li>
          {/each}
        </ul>
      {/if}
      <ol class="timeline">
        {#each entries as entry, i (entry.id)}
          <li class={{ current: entry.id === 'live', gone: i === 0 && deleted }}>
            {@render version(entry, entries[i + 1])}
          </li>
        {/each}
      </ol>
    </section>

    <section class="viewer" aria-label="Changes">
      {#if missing}
        <p class="notice">This version no longer exists. Syncthing may have removed it.</p>
      {:else if selected}
        {#if conflict}
          <section class="about-conflict" aria-label="About this conflict">
            <p>
              <strong>Two devices changed this file before they had synced.</strong>
              {deleted ? 'Only the conflict copy is left:' : 'Syncthing kept both changes, in two files:'}
            </p>
            <dl>
              <dt>{#if from === 'live'}<span class="minus">−</span>{' '}{/if}{parts[1]}</dt>
              <dd>{deleted ? 'Deleted.' : 'The current file.'} {winnerOf(conflict.winner)}.</dd>
              <dt>{#if from === 'live'}<span class="plus">+</span>{' '}{/if}{conflict.name}</dt>
              <dd>The conflict copy, with the change from another device. Syncthing does not record which one.</dd>
            </dl>
            <p>
              {#if deleted}
                The copy syncs to all your devices. Rename it to keep it, or delete it, on any device.
              {:else}
                Both files sync to all your devices. Take over what you need from the copy, then delete it on any device.
              {/if}
              {#if from === 'live'}
                Below, <span class="minus">−</span> lines are only in the current file, and
                <span class="plus">+</span> lines are only in the copy.
              {/if}
            </p>
          </section>
        {/if}
        <div class="choice">
          <strong>{selected.title}</strong>
          {#if !isPicture(path)}
            <label>
              compared with
              <select value={from} onchange={(e) => replaceRoute({ v: selected.id, from: e.currentTarget.value || 'none', line: '' })}>
                <option value="">nothing, show the text</option>
                {#each all as entry (entry.id)}
                  {#if entry !== selected}<option value={entry.id}>{label(entry)}</option>{/if}
                {/each}
              </select>
            </label>
          {/if}
          <a href={download(selected.id)} download>Download</a>
        </div>
        {#if isPicture(path)}
          {#key picture(selected)}
            <Picture src={picture(selected)} alt={selected.title} />
          {/key}
        {:else}
          {#key `${from}\n${selected.id}\n${route.line}`}
            <Compare {folder} {path} {from} to={selected.id} />
          {/key}
        {/if}
      {/if}
    </section>
  </div>
{/if}
