<script lang="ts">
  /**
   * The content of the macOS "Restore Files" window (RestoreView.swift): a list of folders and
   * files on the left, the selected file's versions and the destination on the right.
   * Deleted files are greyed with a "Deleted" tag. Folders open with one click.
   */
  import { onMount } from 'svelte';
  import { Icon } from '../ui';
  import { restore } from '../model/restore.svelte';
  import { bytes } from '../model/format';

  const date = (s: number) => new Date(s * 1000).toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' });
  const dateTime = (s: number) => new Date(s * 1000).toLocaleString('en-US', { month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit' });
  // Opening the window starts at the top of the backup.
  onMount(() => restore.reset());
  const rows = $derived(restore.rows);
  const file = $derived(restore.selectedFile);
</script>

<div class="browser">
  <section class="list" aria-label="Backed-up files">
    {#if !restore.backups.length}
      <div class="empty"><Icon name="hard-drive" size={30} /><strong>No backup to restore from</strong><span>Restoring works with backups on your Glaze server.</span></div>
    {:else if !rows.length}
      <div class="empty">
        <Icon name={restore.searching ? 'search' : 'folder'} size={30} />
        <strong>{restore.searching ? `No files named “${restore.search}”` : 'Nothing here'}</strong>
        {#if !restore.searching}<span>This folder has no backed-up files.</span>{/if}
      </div>
    {:else}
      <ul>
        {#each rows as r (r.path)}
          <li>
            <button class="row" class:dir={r.folder} class:sel={restore.selection === r.path} class:gone={r.deleted}
              onclick={() => (r.folder ? restore.open(r.path) : restore.select(r.path))}>
              <Icon name={r.folder ? 'folder' : 'file'} size={18} />
              <span class="what">
                <span class="name">{r.name}
                  {#if r.deleted}<em>Deleted</em>{/if}
                  {#if r.file && !r.file.versions.length}<em>Not backed up yet</em>{/if}
                </span>
                {#if r.parent}<small>{r.parent}</small>{/if}
              </span>
              {#if r.folder}
                <span class="meta">{r.fileCount.toLocaleString('en-US')} {r.fileCount === 1 ? 'file' : 'files'}</span>
                <Icon name="chevron-right" size={12} />
              {:else if r.file}
                <span class="meta">{date(r.file.mtime)}</span>
                <span class="meta size">{bytes(r.file.size, 1)}</span>
              {/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <aside class="detail">
    {#if file}
      <h3>{file.path.split('/').pop()}{#if !file.existsLocally}<em>Deleted</em>{/if}</h3>
      {#if !file.existsLocally}<p class="sub">You deleted this from your Mac. The backup still has it.</p>{/if}
      {#if file.versions.length}
        <h4>{file.versions.length === 1 ? 'Version' : 'Versions'}</h4>
        <ul class="versions">
          {#each file.versions as v, i (v.uploadedAt)}
            <li>
              <button class:sel={restore.chosenVersion?.uploadedAt === v.uploadedAt} onclick={() => (restore.selectedVersion = v.uploadedAt)}>
                <span class="radio"></span>
                <span><strong>{dateTime(v.uploadedAt)}</strong><small>{i === 0 ? 'Latest · ' : ''}{bytes(v.size, 1)}</small></span>
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="sub">This file hasn't been backed up yet, so there's nothing to restore.</p>
      {/if}
    {:else}
      <h3>Get a file back</h3>
      <p class="sub">Open folders to find it, or search by name. Choose a file to see its versions.</p>
    {/if}

    <div class="dest">
      <h4>Restore to</h4>
      <p><Icon name="folder" size={14} />{restore.destination}</p>
      {#if restore.outcome}
        <p class="outcome" class:err={restore.outcome.isError}>
          <Icon name={restore.outcome.isError ? 'alert-triangle' : 'check-circle'} size={14} />{restore.outcome.text}
        </p>
        {#if restore.outcome.restored}<button class="btn">Show in Finder</button>{/if}
      {/if}
      <div class="buttons">
        <button class="btn">Change…</button>
        <button class="btn primary" disabled={!restore.canRestore} onclick={() => restore.restore()}>{restore.restoring ? 'Restoring…' : 'Restore'}</button>
      </div>
    </div>
  </aside>
</div>

<style>
  .browser { display: flex; height: 100%; min-height: 0; }
  .list { flex: 1; min-width: 0; overflow: auto; padding: 6px 8px; }
  ul { list-style: none; margin: 0; padding: 0; }
  .row { width: 100%; display: flex; align-items: center; gap: 10px; padding: 6px 8px; border: 0; border-radius: 8px; background: none; font: inherit; text-align: left; cursor: default; color: var(--text); }
  .row :global(.g-icon) { flex: none; color: var(--text-2); }
  .row.dir > :global(.g-icon:first-child) { color: var(--accent); }
  .row.sel { background: color-mix(in srgb, var(--accent) 22%, transparent); }
  .row.gone { color: var(--text-2); }
  .what { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name { display: flex; align-items: center; gap: 6px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  small { color: var(--text-2); font-size: 11px; }
  em { font-style: normal; font-size: 10px; font-weight: 500; color: var(--text-2); padding: 1px 6px; border-radius: 99px; background: var(--bg-selected); }
  .meta { color: var(--text-2); font-size: 12px; white-space: nowrap; }
  .size { min-width: 58px; text-align: right; }
  .empty { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; color: var(--text-2); text-align: center; padding: 30px; }
  .empty strong { color: var(--text); font-size: 15px; }

  .detail { width: 280px; flex: none; border-left: 1px solid var(--separator); padding: 18px; display: flex; flex-direction: column; gap: 10px; }
  h3 { margin: 0; font-size: 14px; font-weight: 600; display: flex; align-items: baseline; gap: 6px; flex-wrap: wrap; }
  h4 { margin: 0; font-size: 12px; font-weight: 500; color: var(--text-2); }
  .sub { margin: 0; color: var(--text-2); font-size: 12px; }
  .versions { display: flex; flex-direction: column; gap: 2px; max-height: 190px; overflow: auto; }
  .versions button { width: 100%; display: flex; align-items: flex-start; gap: 8px; padding: 5px 8px; border: 0; border-radius: 8px; background: none; font: inherit; text-align: left; cursor: default; color: var(--text); }
  .versions button.sel { background: color-mix(in srgb, var(--accent) 18%, transparent); }
  .versions span:last-child { display: flex; flex-direction: column; }
  .versions strong { font-weight: 400; }
  .radio { width: 13px; height: 13px; margin-top: 2px; border-radius: 50%; border: 1px solid var(--text-3); flex: none; }
  .sel .radio { border: 4px solid var(--accent); }

  .dest { margin-top: auto; border-top: 1px solid var(--separator); padding-top: 12px; display: flex; flex-direction: column; gap: 8px; }
  .dest p { margin: 0; display: flex; gap: 6px; align-items: baseline; font-size: 12px; word-break: break-word; }
  .outcome :global(.g-icon) { color: var(--ok); }
  .outcome.err :global(.g-icon) { color: var(--warn); }
  .buttons { display: flex; justify-content: space-between; }
  .btn { padding: 6px 16px; border-radius: 999px; border: 0; font: inherit; background: var(--glass-fill); box-shadow: var(--glass-edge), 0 1px 3px rgba(0,0,0,.12); cursor: default; align-self: flex-start; }
  .btn.primary { background: var(--accent); color: var(--accent-text); }
  .btn:disabled { opacity: .4; pointer-events: none; }
</style>
