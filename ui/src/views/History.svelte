<script lang="ts">
  import { getDownloadContentUrl, listVersions } from '../lib/client';
  import { bytes, count, day, fullTime, splitPath, time } from '../lib/format';
  import { href, replaceRoute, resource, route } from '../lib/state.svelte';
  import Compare from './Compare.svelte';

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

  // Without a choice in the URL, show the latest change.
  const index = $derived(Math.max(0, entries.findIndex((e) => e.id === route.v)));
  const selected = $derived(entries[index]);
  const missing = $derived(route.v !== '' && entries.length > 0 && selected?.id !== route.v);
  /** Compared with the version before it, unless something else was chosen. */
  const from = $derived.by(() => {
    if (route.from === 'none') return '';
    const chosen = entries.find((e) => e.id === route.from && e !== selected);
    return (chosen ?? entries[index + 1])?.id ?? '';
  });

  const download = (id: string) => getDownloadContentUrl({ folder, path, version: id });

  /** Size change compared with the version before it, which is next in the list. */
  function growth(size: number, older: Entry | undefined): string {
    if (!older) return '';
    const diff = size - older.size;
    return diff === 0 ? 'same size' : `${diff > 0 ? '+' : '−'}${bytes(Math.abs(diff))}`;
  }
</script>

<header>
  <a class="back" href={route.v ? href({ v: '', from: '', line: '' }) : href({ folder: '', path: '' })}>
    {route.v ? 'All versions' : 'Back to list'}
  </a>
  <h1>{parts[1]}</h1>
  <p class="where">{[folder, parts[0].slice(0, -1)].filter(Boolean).join(' / ')}</p>
</header>

{#if history.error}
  <p class="notice error" role="alert">{history.error}</p>
{:else if history.data}
  <div class={['history', { viewing: route.v }]}>
    <section class="versions" aria-label="Versions">
      <p class="summary">
        {history.data.added === null
          ? count(history.data.versions.length, 'saved version')
          : `Added ${when(history.data.added)}`}{deleted ? ', file deleted' : ''}
      </p>
      {#if history.data.state === 'unknown'}
        <p class="hint">The synced folder cannot be read, so the current file is not shown.</p>
      {/if}
      <ol class="timeline">
        {#each entries as entry, i (entry.id)}
          <li class={{ current: entry.id === 'live', gone: i === 0 && deleted }}>
            <a href={href({ v: entry.id, from: '', line: '' })} aria-current={i === index && !missing ? 'true' : undefined}>
              <strong title={entry.exact}>{entry.title}</strong>
              {#if entry.detail}<span>{entry.detail}</span>{/if}
              <span class="size">{bytes(entry.size)} <small>{growth(entry.size, entries[i + 1])}</small></span>
            </a>
          </li>
        {/each}
      </ol>
    </section>

    <section class="viewer" aria-label="Changes">
      {#if missing}
        <p class="notice">This version no longer exists. Syncthing may have removed it.</p>
      {:else if selected}
        <div class="choice">
          <strong>{selected.title}</strong>
          <label>
            compared with
            <select value={from} onchange={(e) => replaceRoute({ v: selected.id, from: e.currentTarget.value || 'none', line: '' })}>
              <option value="">nothing, show the text</option>
              {#each entries as entry (entry.id)}
                {#if entry !== selected}<option value={entry.id}>{entry.title}</option>{/if}
              {/each}
            </select>
          </label>
          <a href={download(selected.id)} download>Download</a>
        </div>
        {#key `${from}\n${selected.id}\n${route.line}`}
          <Compare {folder} {path} {from} to={selected.id} />
        {/key}
      {/if}
    </section>
  </div>
{/if}
