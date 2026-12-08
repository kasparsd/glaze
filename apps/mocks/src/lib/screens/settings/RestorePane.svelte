<script lang="ts">
  /**
   * Restore is the moment of truth. Optimise for: find it fast (search or
   * browse), pick the right version, get it back without overwriting anything.
   *
   * API reality (docs/protocol/spec.md §6): *creating* a restore is a website
   * action today; listing prepared restores (restoreinfo) and downloading them
   * is all client API, with download links re-minted on every poll. So the app
   * hands the request to backblaze.com, then picks the result up by itself.
   */
  import { Badge, Button, Callout, Group, Icon, ProgressBar, Row, Segmented, TextField } from '../../ui';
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
  let requested = $state<string | null>(null);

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
    requested = null;
    if (e.node.kind === 'folder') { trail = [...e.path, e.node.name]; selected = null; query = ''; }
    else { selected = e.node.name; version = 'v0'; }
  }

  const icon = (n: FileNode) => n.kind === 'folder' ? 'folder' : /\.(heic|png|jpg)$/i.test(n.name) ? 'image' : /\.(mov|mp4)$/i.test(n.name) ? 'film' : /\.(wav|mp3)$/i.test(n.name) ? 'music' : 'file';
</script>

<PaneHeader title="Restore" subtitle="Get back any file from the last {store.account.retention}, including ones you deleted." />

{#if store.restores.length}
  <Group title="Your restores" footer="Glaze checks for restores you request on backblaze.com and downloads them for you. Files go to Downloads › Glaze Restores and never overwrite anything.">
    {#each store.restores as r (r.id)}
      <Row title={r.name} subtitle="{f.count(r.files)} {r.files === 1 ? "file" : "files"} · {f.bytes(r.bytes)} · requested {f.ago(r.requested, store.now)}{r.encrypted ? ' · unlocked with your private key on this computer' : ''}" icon={r.state === 'done' ? 'check-circle' : 'archive'} iconTone={r.state === 'done' ? 'ok' : 'busy'}>
        {#if r.state === 'downloading'}<div class="dl"><ProgressBar value={r.progress} /></div>{/if}
        {#snippet trailing()}
          {#if r.state === 'preparing'}<Badge tone="busy">Preparing…</Badge>
          {:else if r.state === 'ready'}<Button small variant="primary" icon="download" onclick={() => store.downloadRestore(r.id)}>Download</Button>
          {:else if r.state === 'downloading'}<span>{Math.round(r.progress)}%</span>
          {:else}<Button small variant="plain">{terms[p].revealIn}</Button>{/if}
        {/snippet}
      </Row>
    {/each}
  </Group>
{/if}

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

<div class="split">
  <div class="list">
    {#each visible as e (e.path.join('/') + e.node.name)}
      <Row
        title={e.node.name}
        subtitle={query ? homePath(p, e.path) : e.node.kind === 'file' ? `${f.bytes(e.node.bytes ?? 0)} · ${f.dateTime(e.node.modified!)}` : `${e.node.children?.length ?? 0} items`}
        icon={icon(e.node)}
        selected={e.node.name === selected}
        chevron={e.node.kind === 'folder'}
        onclick={() => open(e)}
      >
        {#snippet trailing()}{#if e.node.deleted}<Badge tone="warn">Deleted</Badge>{/if}{/snippet}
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
      <Group title="Versions ({file.versions?.length ?? 0})">
        {#each file.versions ?? [] as v, i (v.id)}
          <Row title={i === 0 ? `Latest · ${f.dateTime(v.at)}` : f.dateTime(v.at)} subtitle={f.bytes(v.bytes)} selected={version === v.id} onclick={() => { version = v.id; requested = null; }} />
        {/each}
      </Group>
      {#if requested === file.name}
        <Callout tone="info" title="Finish on backblaze.com">Confirm the restore in your browser. It shows up under Your restores when it’s ready, usually within minutes.</Callout>
      {:else}
        <Button variant="primary" icon="external" full onclick={() => { requested = file!.name; store.requestRestore(file!.name, file!.bytes ?? 0, 1); }}>Restore this version…</Button>
        <p class="fine">Opens backblaze.com to confirm. Glaze downloads it when it’s ready.</p>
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
  .dl { margin-top: 6px; max-width: 260px; }
  .detail :global(.g-group .body) { max-height: 220px; overflow: auto; }
</style>
