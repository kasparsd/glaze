<script lang="ts">
  /**
   * Restore is the moment of truth. Optimise for: find it fast (search or
   * browse), pick the right version, get it back without overwriting anything.
   */
  import { Badge, Button, Group, Icon, RadioButtons, Row, Segmented, SelectorBar, TextField } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { homePath, terms, usePlatform } from '../../model/platform';
  import type { FileNode } from '../../model/types';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';

  const p = usePlatform();
  let trail = $state<string[]>(['Documents', 'Writing']);
  let selected = $state<string | null>('novel — chapter 12.docx');
  let version = $state('v0');
  let query = $state('');
  let showDeleted = $state<'all' | 'deleted'>('all');
  let restored = $state(false);

  function nodeAt(path: string[]): FileNode {
    let n = store.tree;
    for (const seg of path) n = n.children?.find((c) => c.name === seg) ?? n;
    return n;
  }

  function flatten(n: FileNode, path: string[] = []): { node: FileNode; path: string[] }[] {
    return (n.children ?? []).flatMap((c) => (c.kind === 'file' ? [{ node: c, path }] : flatten(c, [...path, c.name])));
  }

  const folder = $derived(nodeAt(trail));
  const entries = $derived.by(() => {
    if (query.trim()) {
      const q = query.toLowerCase();
      return flatten(store.tree).filter((e) => e.node.name.toLowerCase().includes(q));
    }
    return (folder.children ?? []).map((node) => ({ node, path: trail }));
  });
  const visible = $derived(showDeleted === 'deleted' ? entries.filter((e) => e.node.deleted) : entries);
  const file = $derived(entries.find((e) => e.node.name === selected)?.node ?? null);

  function open(e: { node: FileNode; path: string[] }) {
    restored = false;
    if (e.node.kind === 'folder') { trail = [...e.path, e.node.name]; selected = null; query = ''; }
    else { selected = e.node.name; version = 'v0'; }
  }

  const icon = (n: FileNode) => n.kind === 'folder' ? 'folder' : /\.(heic|png|jpg)$/i.test(n.name) ? 'image' : /\.(mov|mp4)$/i.test(n.name) ? 'film' : /\.(wav|mp3)$/i.test(n.name) ? 'music' : 'file';
</script>

<PaneHeader title="Restore" subtitle="Get back any file from the last {store.account.retention}, including ones you deleted." />

{#if p === 'windows'}
  <!-- WinUI: an AutoSuggestBox (magnifier at its right end) and a SelectorBar for All files / Deleted. -->
  <div class="toolbar">
    <label class="suggest">
      <input type="search" placeholder="Search backed-up files" aria-label="Search backed-up files" bind:value={query} />
      <Icon name="search" size={14} />
    </label>
    <SelectorBar value={showDeleted} onchange={(v) => (showDeleted = v)} options={[{ value: 'all', label: 'All files' }, { value: 'deleted', label: 'Deleted' }]} />
  </div>

  <!-- BreadcrumbBar: text items with chevron separators, the root first. -->
  <nav class="crumbs win" aria-label="Path">
    <button onclick={() => { trail = []; query = ''; }}>Backed-up files</button>
    {#each trail as seg, i (i)}
      <Icon name="chevron-right" size={10} />
      <button onclick={() => (trail = trail.slice(0, i + 1))}>{seg}</button>
    {/each}
    {#if query}<span class="hint">· results for “{query}”</span>{/if}
  </nav>
{:else}
<div class="toolbar">
  <div class="search"><TextField icon="search" placeholder="Search backed-up files" bind:value={query} /></div>
  <Segmented value={showDeleted} onchange={(v) => (showDeleted = v)} options={[{ value: 'all', label: 'All files' }, { value: 'deleted', label: 'Deleted' }]} />
</div>

<nav class="crumbs">
  <button onclick={() => { trail = []; query = ''; }}><Icon name="home" size={13} /></button>
  {#each trail as seg, i (i)}
    <Icon name="chevron-right" size={11} />
    <button onclick={() => (trail = trail.slice(0, i + 1))}>{seg}</button>
  {/each}
  {#if query}<span class="hint">· results for “{query}”</span>{/if}
</nav>
{/if}

<div class="split">
  <div class="list">
    {#each visible as e (e.path.join('/') + e.node.name)}
      <Row
        title={e.node.name}
        subtitle={query ? homePath(p, e.path) : e.node.kind === 'file' ? `${f.bytes(e.node.bytes ?? 0)} · ${f.dateTime(e.node.modified!)}` : `${e.node.children?.length ?? 0} items`}
        icon={icon(e.node)}
        selected={e.node.name === selected}
        chevron={p !== 'windows' && e.node.kind === 'folder'}
        onclick={() => open(e)}
      >
        {#snippet trailing()}{#if e.node.deleted}{#if p === 'windows'}<span class="del">Deleted</span>{:else}<Badge tone="warn">Deleted</Badge>{/if}{/if}{/snippet}
      </Row>
    {:else}
      <p class="empty">No matching files.</p>
    {/each}
  </div>

  <aside class="detail">
    {#if file}
      <div class="file-head">
        <Icon name={icon(file)} size={34} />
        <strong>{file.name}</strong>
        <span>{homePath(p, trail)}</span>
      </div>
      {#if p === 'windows'}
        <!-- RadioButtons: one per version. -->
        <h3 class="versions">Versions ({file.versions?.length ?? 0})</h3>
        <RadioButtons label="Versions" value={version}
          onchange={(v) => { version = v; restored = false; }}
          options={(file.versions ?? []).map((v, i) => ({ value: v.id, label: i === 0 ? `Latest · ${f.dateTime(v.at)}` : f.dateTime(v.at) }))} />
      {:else}
      <Group title="Versions ({file.versions?.length ?? 0})">
        {#each file.versions ?? [] as v, i (v.id)}
          <Row title={i === 0 ? `Latest · ${f.dateTime(v.at)}` : f.dateTime(v.at)} subtitle={f.bytes(v.bytes)} selected={version === v.id} onclick={() => { version = v.id; restored = false; }} />
        {/each}
      </Group>
      {/if}
      {#if restored}
        <p class="done"><Icon name="check-circle" size={14} /> Restored to Downloads › Glaze Restores. <a href="#reveal">{terms[p].revealIn}</a></p>
      {:else}
        <Button variant="primary" icon={p === 'windows' ? undefined : 'download'} full onclick={() => (restored = true)}>Restore to Downloads</Button>
        <p class="fine">Restored files never overwrite what’s on your computer.</p>
      {/if}
    {:else}
      <p class="empty">Select a file to see its versions.</p>
    {/if}
  </aside>
</div>

<style>
  .toolbar { display: flex; gap: 10px; align-items: end; }
  .search { flex: 1; }
  .crumbs { display: flex; align-items: center; gap: 4px; color: var(--text-2); font-size: var(--fs-small); flex-wrap: wrap; }
  .crumbs button { border: 0; background: none; padding: 2px 4px; border-radius: 4px; color: var(--text); cursor: default; display: flex; }
  .crumbs button:hover { background: var(--bg-hover); }
  .hint { margin-left: 4px; }
  .split { display: grid; grid-template-columns: 1.35fr 1fr; gap: 16px; min-height: 0; }
  .list { background: var(--bg-group); border-radius: var(--r-md); overflow: auto; max-height: 440px; box-shadow: inset 0 0 0 .5px var(--separator); }
  .list > :global(.g-row + .g-row) { box-shadow: inset 0 1px 0 var(--separator); }
  .detail { display: flex; flex-direction: column; gap: 12px; }
  .file-head { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 4px; padding: 8px 0; color: var(--text-2); }
  .file-head strong { color: var(--text); font-weight: 600; word-break: break-word; }
  .file-head span { font-size: var(--fs-small); }
  .empty { color: var(--text-2); text-align: center; padding: 24px; margin: 0; }
  .fine { margin: 0; text-align: center; font-size: var(--fs-small); color: var(--text-2); }
  .done { margin: 0; display: flex; gap: 6px; align-items: center; color: var(--ok); font-size: var(--fs-small); flex-wrap: wrap; }
  .done a { color: var(--accent); text-decoration: none; }
  .suggest { flex: 1; display: flex; align-items: center; gap: 8px; min-height: 32px; padding: 0 11px; border-radius: 4px; background: var(--control-bg); border: 1px solid var(--control-border); border-bottom-color: var(--text-3); color: var(--text-2); }
  .suggest:focus-within { border-bottom: 2px solid var(--accent); }
  .suggest input { flex: 1; min-width: 0; border: 0; outline: none; background: none; font: inherit; color: var(--text); }
  .suggest input::placeholder { color: var(--text-2); }
  .crumbs.win button { font-size: 14px; }
  .crumbs.win :global(.g-icon) { color: var(--text-2); }
  .del { color: var(--warn); font-size: var(--fs); }
  .versions { margin: 4px 0 -4px; font-size: var(--fs-head); font-weight: 600; }
  :global(.p-windows) .toolbar { align-items: center; }
  :global(.p-windows) .list { align-self: start; max-height: 360px; }
  .detail :global(.g-radios) { max-height: 200px; overflow: auto; }
  :global(.p-windows) .list { padding: 4px; background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); }
  :global(.p-windows) .list :global(.g-row) { min-height: 48px; padding: 6px 12px; gap: 12px; background: transparent; box-shadow: none; }
  :global(.p-windows) .list > :global(.g-row + .g-row) { box-shadow: none; }
  :global(.p-windows) .file-head strong { font-size: var(--fs); }
  .detail :global(.g-group .body) { max-height: 220px; overflow: auto; }
</style>
