<script lang="ts">
  /**
   * The content of the macOS "Restore Files" window (RestoreView.swift), standard components:
   * a sidebar `List` of the backed-up folders (several folders only), a `Table` (Name, Date Modified,
   * Size) with Finder-style double-click to open a folder, and an `.inspector` with a grouped `Form`:
   * the version `Picker(.radioGroup)`, the destination `LabeledContent`, and a default-action
   * Restore button. Empty states are `ContentUnavailableView`s. Deleted files are greyed with a trash label.
   */
  import { onMount } from 'svelte';
  let { sidebar = false }: { sidebar?: boolean } = $props();
  import { Icon } from '../ui';
  import { restore } from '../model/restore.svelte';
  import { bytes } from '../model/format';

  const date = (s: number) => new Date(s * 1000).toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' });
  const dateTime = (s: number) => new Date(s * 1000).toLocaleString('en-US', { month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit' });
  // Opening the window starts at the top of the backup.
  onMount(() => restore.reset());
  type Column = 'name' | 'date' | 'size';
  const columns: { id: Column; label: string; css: string }[] = [
    { id: 'name', label: 'Name', css: '' }, { id: 'date', label: 'Date Modified', css: 'd' }, { id: 'size', label: 'Size', css: 'z' },
  ];
  /** Unsorted until a heading is clicked: folders first. */
  let sort = $state<{ by: Column | null; down: boolean }>({ by: null, down: false });
  const sortBy = (by: Column) => (sort = { by, down: sort.by === by && !sort.down });
  const key = (r: (typeof restore.rows)[number]) => (sort.by === 'date' ? r.file?.mtime ?? 0 : r.folder ? r.fileCount : r.file?.size ?? 0);
  const rows = $derived.by(() => {
    if (!sort.by) return restore.rows;
    const list = [...restore.rows].sort((a, b) => (sort.by === 'name' ? a.name.localeCompare(b.name, 'en', { numeric: true }) : key(a) - key(b)));
    return sort.down ? list.reverse() : list;
  });
  let menu = $state<{ path: string; folder: boolean; x: number; y: number } | null>(null);
  const file = $derived(restore.selectedFile);
</script>

<svelte:window onclick={() => (menu = null)} />

<div class="browser">
  {#if sidebar}
    <nav class="side" aria-label="Folders">
      <h5>Folders</h5>
      <ul>
        {#if restore.roots.length > 1}
          <li><button class:sel={restore.sidebarSelection === ''} onclick={() => restore.openTop()}><Icon name="hard-drive" size={15} />All Folders</button></li>
        {/if}
        {#each restore.roots as r (r)}
          <li><button class:sel={restore.sidebarSelection === r} onclick={() => restore.open(r)}><Icon name="folder" size={15} />{restore.displayName(r)}</button></li>
        {/each}
      </ul>
    </nav>
  {/if}

  <section class="list" aria-label="Backed-up files">
    {#if !restore.backups.length}
      <div class="empty"><Icon name="hard-drive" size={34} /><strong>No backup to restore from</strong><span>Restoring works with backups on your Glaze server.</span></div>
    {:else if !rows.length}
      <div class="empty">
        <Icon name={restore.searching ? 'search' : 'folder'} size={34} />
        <strong>{restore.searching ? `No files named “${restore.search}”` : 'Nothing here'}</strong>
        {#if !restore.searching}<span>This folder has no backed-up files.</span>{/if}
      </div>
    {:else}
      <table>
        <thead><tr>
          {#each columns as c (c.id)}
            <th class={c.css} aria-sort={sort.by === c.id ? (sort.down ? 'descending' : 'ascending') : 'none'}>
              <button class="head" onclick={() => sortBy(c.id)}>{c.label}{#if sort.by === c.id}<span>{sort.down ? '⌄' : '⌃'}</span>{/if}</button>
            </th>
          {/each}
        </tr></thead>
        <tbody>
          {#each rows as r (r.path)}
            <tr class:sel={restore.selection === r.path} class:gone={r.deleted}
              onclick={() => (r.folder ? (restore.selection = r.path) : restore.select(r.path))}
              ondblclick={() => r.folder && restore.open(r.path)}
              oncontextmenu={(e) => { e.preventDefault(); if (r.folder) restore.selection = r.path; else restore.select(r.path); menu = { path: r.path, folder: r.folder, x: e.offsetX + 24, y: (e.currentTarget as HTMLElement).offsetTop + 22 }; }}>
              <td>
                <span class="nm">
                  <Icon name={r.folder ? 'folder' : 'file'} size={16} />
                  <span class="what">
                    <span class="name">{r.name}
                      {#if r.deleted}<em><Icon name="trash" size={11} />Deleted</em>{/if}
                      {#if r.file && !r.file.versions.length}<em>Not backed up yet</em>{/if}
                    </span>
                    {#if r.parent}<small>{r.parent}</small>{/if}
                  </span>
                </span>
              </td>
              <td class="d">{r.file ? date(r.file.mtime) : ''}</td>
              <td class="z">{r.folder ? `${r.fileCount.toLocaleString('en-US')} ${r.fileCount === 1 ? 'file' : 'files'}` : r.file ? bytes(r.file.size, 1) : ''}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if menu}
        <div class="ctx" role="menu" style:left="{menu.x}px" style:top="{menu.y}px">
          {#if menu.folder}
            <button role="menuitem" onclick={() => restore.open(menu!.path)}>Open</button>
          {:else}
            <button role="menuitem" disabled={!restore.canRestore} onclick={() => restore.restore()}>Restore</button>
          {/if}
        </div>
      {/if}
    {/if}
  </section>

  {#if restore.showInspector}
    <aside class="detail" aria-label="Details">
      <div class="form">
        {#if file}
          <div class="group">
            <h3>{file.path.split('/').pop()}</h3>
            {#if !file.existsLocally}<p class="sub"><Icon name="trash" size={13} />You deleted this from your Mac. The backup still has it.</p>{/if}
          </div>
          {#if file.versions.length}
            <h4>{file.versions.length === 1 ? 'Version' : 'Versions'}</h4>
            <div class="group" role="radiogroup" aria-label="Version">
              {#each file.versions as v, i (v.uploadedAt)}
                <button role="radio" aria-checked={restore.chosenVersion?.uploadedAt === v.uploadedAt} class:sel={restore.chosenVersion?.uploadedAt === v.uploadedAt}
                  onclick={() => (restore.selectedVersion = v.uploadedAt)}>
                  <span><strong>{dateTime(v.uploadedAt)}</strong><small>{i === 0 ? 'Latest · ' : ''}{bytes(v.size, 1)}</small></span>
                  <span class="radio"></span>
                </button>
              {/each}
            </div>
          {:else}
            <div class="group"><p class="sub">This file hasn't been backed up yet, so there's nothing to restore.</p></div>
          {/if}
        {:else}
          <h4>Get a file back</h4>
          <div class="group"><p class="sub">Open folders to find it, or search by name. Choose a file to see its versions.</p></div>
        {/if}

        <h4>Restore to</h4>
        <div class="group row">
          <span class="where"><Icon name="folder" size={14} />{restore.destination}</span>
          <button class="btn">Change…</button>
        </div>
        {#if restore.outcome}
          <div class="group">
            <p class="outcome" class:err={restore.outcome.isError}>
              <Icon name={restore.outcome.isError ? 'alert-triangle' : 'check-circle'} size={14} />{restore.outcome.text}
            </p>
            {#if restore.outcome.restored}<button class="btn">Show in Finder</button>{/if}
          </div>
        {/if}
      </div>
      <div class="foot">
        <button class="btn primary" disabled={!restore.canRestore} onclick={() => restore.restore()}>{restore.restoring ? 'Restoring…' : 'Restore'}</button>
      </div>
    </aside>
  {/if}
</div>

<style>
  .browser { display: flex; height: 100%; min-height: 0; }
  .side { width: 180px; flex: none; padding: 10px 8px; background: var(--bg-sidebar); border-right: 1px solid var(--separator); }
  .side h5 { margin: 6px 8px; font-size: 11px; font-weight: 600; color: var(--text-2); }
  .side ul { list-style: none; margin: 0; padding: 0; }
  .side button { width: 100%; display: flex; align-items: center; gap: 8px; padding: 5px 8px; border: 0; border-radius: 8px; background: none; font: inherit; color: var(--text); text-align: left; cursor: default; }
  .side button.sel { background: var(--bg-selected); }
  .side :global(.g-icon) { color: var(--accent); }
  .list { position: relative; flex: 1; min-width: 0; overflow: auto; background: var(--bg-content); }
  .head { display: flex; justify-content: space-between; width: 100%; border: 0; background: none; padding: 0; font: inherit; color: inherit; cursor: default; }
  .ctx { position: absolute; z-index: 3; min-width: 120px; padding: 4px; border-radius: 10px; background: var(--bg-window); box-shadow: var(--shadow-window), 0 0 0 .5px var(--border); }
  .ctx button { width: 100%; text-align: left; border: 0; background: none; padding: 4px 12px; border-radius: 6px; font: inherit; font-size: 13px; color: var(--text); }
  .ctx button:hover { background: var(--accent); color: var(--accent-text); }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  th { position: sticky; top: 0; text-align: left; font-weight: 500; font-size: 12px; color: var(--text-2); padding: 5px 10px; background: var(--bg-content); border-bottom: 1px solid var(--separator); }
  td { padding: 5px 10px; white-space: nowrap; color: var(--text); }
  tbody tr:nth-child(even) { background: var(--bg-hover); }
  tr.sel, tr.sel:nth-child(even) { background: var(--bg-selected); }
  tr.gone td { color: var(--text-2); }
  .d, .z { color: var(--text-2); width: 120px; }
  .z { width: 84px; }
  .nm { display: flex; align-items: center; gap: 8px; }
  .nm :global(.g-icon) { flex: none; color: var(--text-2); }
  .what { display: flex; flex-direction: column; min-width: 0; }
  .name { display: flex; align-items: center; gap: 6px; overflow: hidden; text-overflow: ellipsis; }
  small { color: var(--text-2); font-size: 11px; }
  em { display: inline-flex; align-items: center; gap: 3px; font-style: normal; font-size: 11px; color: var(--text-2); }
  .empty { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; color: var(--text-2); text-align: center; padding: 30px; }
  .empty strong { color: var(--text); font-size: 17px; }

  .detail { width: 280px; flex: none; display: flex; flex-direction: column; background: var(--bg-window); border-left: 1px solid var(--separator); }
  .form { flex: 1; min-height: 0; overflow: auto; padding: 10px 14px; display: flex; flex-direction: column; gap: 6px; }
  h3 { margin: 0; font-size: 14px; font-weight: 600; word-break: break-word; }
  h4 { margin: 8px 6px 0; font-size: 12px; font-weight: 600; color: var(--text-2); }
  .group { background: var(--bg-group); border-radius: var(--r-md); padding: 8px 10px; display: flex; flex-direction: column; gap: 6px; box-shadow: inset 0 0 0 .5px var(--separator); }
  .group.row { flex-direction: row; align-items: center; justify-content: space-between; gap: 8px; }
  .sub { margin: 0; color: var(--text-2); font-size: 12px; display: flex; gap: 6px; align-items: flex-start; }
  [role='radio'] { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 4px 0; border: 0; background: none; font: inherit; color: var(--text); text-align: left; cursor: default; }
  [role='radio'] span:first-child { display: flex; flex-direction: column; }
  [role='radio'] strong { font-weight: 400; }
  .radio { width: 14px; height: 14px; border-radius: 50%; border: 1px solid var(--text-3); background: var(--control-bg); flex: none; }
  .sel .radio { border: 4px solid var(--accent); }
  .where { display: flex; gap: 6px; align-items: flex-start; font-size: 12px; word-break: break-word; }
  .outcome { margin: 0; display: flex; gap: 6px; align-items: baseline; font-size: 12px; }
  .outcome :global(.g-icon) { color: var(--ok); }
  .outcome.err :global(.g-icon) { color: var(--warn); }
  .foot { padding: 10px 14px 14px; display: flex; justify-content: flex-end; }
  .btn { padding: 4px 14px; border-radius: 999px; border: 0; font: inherit; font-size: 12px; color: var(--text); background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); cursor: default; align-self: flex-start; white-space: nowrap; }
  .btn.primary { padding: 6px 18px; font-size: 13px; background: var(--accent); color: var(--accent-text); box-shadow: none; }
  .btn:disabled { opacity: .4; pointer-events: none; }
</style>
