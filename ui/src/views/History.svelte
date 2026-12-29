<script lang="ts">
  import { getDownloadVersionUrl, getHistory } from '../lib/client';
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

  const history = resource((options) => getHistory({ folder, path }, options));
  const parts = $derived(splitPath(path));
  const deleted = $derived(history.data?.state === 'deleted');
  const when = (unix: number) => `${day(unix)}, ${time(unix)}`;

  /** The current file and all saved versions, newest first. */
  const entries = $derived.by<Entry[]>(() => {
    if (!history.data) return [];
    const { live, versions } = history.data;
    const saved = versions.map((v, i) => ({
      id: v.id,
      title: v.written === null ? 'Write time not kept' : `Written ${when(v.written)}`,
      detail: `${i === 0 && deleted ? 'Deleted' : 'Replaced'} ${when(v.replaced)}`,
      exact: fullTime(v.written ?? v.replaced),
      size: v.size,
    }));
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

  const label = (e: Entry) => (e.id === 'live' ? e.title : e.title === 'Write time not kept' ? e.detail : e.title);
  const download = (id: string) => getDownloadVersionUrl({ folder, path, v: id });

  /** Size change compared with the version before it, which is next in the list. */
  function growth(size: number, older: Entry | undefined): string {
    if (!older) return '';
    const diff = size - older.size;
    return diff === 0 ? 'same size' : `${diff > 0 ? '+' : '−'}${bytes(Math.abs(diff))}`;
  }
</script>

<header>
  <a class="back" href={route.v ? href({ v: '', from: '' }) : href({ folder: '', path: '' })}>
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
      <p class="summary">{count(history.data.versions.length, 'saved version')}{deleted ? ', file deleted' : ''}</p>
      {#if history.data.state === 'unknown'}
        <p class="hint">The synced folder cannot be read, so the current file is not shown.</p>
      {/if}
      <ol class="timeline">
        {#each entries as entry, i (entry.id)}
          <li class={{ current: entry.id === 'live', gone: i === 0 && deleted }}>
            <a href={href({ v: entry.id, from: '' })} aria-current={i === index && !missing ? 'true' : undefined}>
              <strong title={entry.exact}>{entry.title}</strong>
              <span>{entry.detail}</span>
              <span class="size">{bytes(entry.size)} <small>{growth(entry.size, entries[i + 1])}</small></span>
            </a>
          </li>
        {/each}
      </ol>
      <p class="hint">
        Syncthing saves a version only when another device changes the file, and removes old ones over time. Some edits
        may be missing.
      </p>
    </section>

    <section class="viewer" aria-label="Changes">
      {#if missing}
        <p class="notice">This version no longer exists. Syncthing may have removed it.</p>
      {:else if selected}
        <div class="choice">
          <strong>{label(selected)}</strong>
          <label>
            compared with
            <select value={from} onchange={(e) => replaceRoute({ v: selected.id, from: e.currentTarget.value || 'none' })}>
              <option value="">nothing, show the text</option>
              {#each entries as entry (entry.id)}
                {#if entry !== selected}<option value={entry.id}>{label(entry)}</option>{/if}
              {/each}
            </select>
          </label>
          <a href={download(selected.id)} download>Download</a>
        </div>
        {#key `${from}\n${selected.id}`}
          <Compare {folder} {path} a={from} b={selected.id} />
        {/key}
      {/if}
    </section>
  </div>
{/if}
