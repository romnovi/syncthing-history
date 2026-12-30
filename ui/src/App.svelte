<script lang="ts">
  import { count, day, time } from './lib/format';
  import type { Tab } from './lib/route';
  import { checkStatus, href, layout, replaceRoute, rescan, route, status } from './lib/state.svelte';
  import Conflicts from './views/Conflicts.svelte';
  import Files from './views/Files.svelte';
  import History from './views/History.svelte';
  import Recent from './views/Recent.svelte';
  import Search from './views/Search.svelte';
  import Splitter from './views/Splitter.svelte';
  import ThemeButton from './views/ThemeButton.svelte';

  let listWidth = $state(0);

  const folders = $derived(status.info?.folders ?? []);
  const conflicts = $derived(
    folders.filter((f) => !route.scope || f.name === route.scope).reduce((sum, f) => sum + f.conflicts, 0),
  );
  /** With a number, where that says something. Most of the time there are no conflicts. */
  const tabs = $derived<[Tab, string, number?][]>([
    ['history', 'History'],
    ['files', 'Files'],
    ...(conflicts || route.tab === 'conflicts' ? [['conflicts', 'Conflicts', conflicts] as [Tab, string, number]] : []),
  ]);
  const problems = $derived([
    ...(status.error ? [status.error] : []),
    ...(status.info?.problems ?? []),
    ...folders.flatMap((f) => (f.error ? [f.error] : [])),
    ...folders
      .filter((f) => f.skipped)
      .map((f) => `${f.name}: ${count(f.skipped, 'entry', 'entries')} could not be read and ${f.skipped === 1 ? 'is' : 'are'} not shown.`),
  ]);

  /** On a narrow screen an open file covers the list, so choosing what to list closes it. */
  function closed() {
    const covered = route.path && matchMedia('(max-width: 760px)').matches;
    return covered ? { folder: '', path: '', v: '', from: '', line: '' } : null;
  }

  let typing: ReturnType<typeof setTimeout> | undefined;
  function search(event: Event & { currentTarget: HTMLInputElement }) {
    const q = event.currentTarget.value;
    clearTimeout(typing);
    typing = setTimeout(() => {
      const close = q && closed();
      // Closing is a step of its own, so that going back opens the file again.
      if (close) location.hash = href({ q, ...close });
      else replaceRoute({ q });
    }, 150);
  }

  let searchBox: HTMLInputElement;
  function clearSearch() {
    clearTimeout(typing);
    replaceRoute({ q: '', inside: '' });
    searchBox.focus();
  }

  void checkStatus();
</script>

<svelte:head>
  <title>{route.path ? `${route.path.split('/').at(-1)} · ` : ''}Syncthing history</title>
</svelte:head>

<div class={['app', { reading: route.path }]}>
  <div class="top">
    <div class="title">
      <a class="brand" href="#tab=history">Syncthing history</a>
      {#if status.info}<span class="version">v{status.info.version}</span>{/if}
    </div>
    {#if folders.length > 1}
      <select
        aria-label="Folder"
        value={route.scope}
        onchange={(e) => (location.hash = href({ scope: e.currentTarget.value, dir: '', ...closed() }))}
      >
        <option value="">All folders</option>
        {#each folders as f (f.name)}<option value={f.name}>{f.name}</option>{/each}
      </select>
    {/if}
    <div class="search">
      <input
        type="search"
        placeholder="Search files"
        aria-label="Search files"
        value={route.q}
        oninput={search}
        bind:this={searchBox}
      />
      {#if route.q}
        <button class="clear" onclick={clearSearch} aria-label="Clear search" title="Clear search">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 7l10 10M17 7 7 17" /></svg>
        </button>
      {/if}
    </div>
    <button onclick={rescan} disabled={status.info?.scanning}>{status.info?.scanning ? 'Scanning…' : 'Rescan'}</button>
    {#if status.info?.scanned}
      <span class="scanned">Scanned {day(status.info.scanned)} at {time(status.info.scanned)}</span>
    {/if}
    <ThemeButton />
  </div>

  {#if problems.length}
    <ul class="problems" role="alert">
      {#each problems as problem, i (i)}<li>{problem}</li>{/each}
    </ul>
  {/if}

  <!-- Limited here and not when it is set, so that it also suits a window that gets smaller. -->
  <div class="panes" style:--list-width={layout.list ? `clamp(200px, ${layout.list}px, 70vw)` : null}>
    <section class="list" aria-label="Files" bind:offsetWidth={listWidth}>
      {#if route.q.trim()}
        <Search q={route.q.trim()} scope={route.scope} />
      {:else}
        <nav class="tabs" aria-label="Lists">
          {#each tabs as [tab, label, number] (tab)}
            <a href={href({ tab, dir: '' })} aria-current={route.tab === tab ? 'page' : undefined}>
              {label}{#if number}{' '}<span class="number">{number.toLocaleString('en')}</span>{/if}
            </a>
          {/each}
        </nav>
        {#if route.tab === 'files'}
          <Files scope={route.scope} dir={route.dir} />
        {:else if route.tab === 'conflicts'}
          <Conflicts scope={route.scope} />
        {:else}
          {#key route.scope}
            <Recent scope={route.scope} />
          {/key}
        {/if}
      {/if}
    </section>

    <Splitter width={listWidth} />

    <main>
      {#if route.path}
        <!-- A new file starts empty instead of showing the previous file's versions. -->
        {#key `${route.folder}\n${route.path}`}
          <History folder={route.folder} path={route.path} />
        {/key}
      {:else}
        <p class="notice">Select a file to see its history.</p>
      {/if}
    </main>
  </div>
</div>
