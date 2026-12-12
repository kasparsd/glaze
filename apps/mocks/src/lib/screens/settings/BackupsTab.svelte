<script lang="ts">
  /**
   * The page for the backup selected in the Settings sidebar. On macOS it mirrors BackupPage in
   * SettingsView.swift: a grouped `Form` with Destination and Folders, then Remove Backup…. Schedule,
   * pause and Exclusions are design only and appear on the other platforms' mocks.
   */
  import { untrack } from 'svelte';
  import { Expander, Icon, Row, Select, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { buttonLabel, osText, usePlatform } from '../../model/platform';
  import { modal } from '../../ui/modal';
  import { backupsView } from '../../model/backups.svelte';
  import { alsoIn, backupDetailLine, backupProblems, destinationName, shortPath } from '../../model/contract';
  import type { Purpose } from '../../model/setup.svelte';
  import ExclusionsPane from './ExclusionsPane.svelte';

  let { onadd, onsetup }: { onadd?: (copyFrom?: string) => void; onsetup?: (mode: Purpose | null) => void } = $props();

  const platform = usePlatform();
  const mac = platform === 'macos';
  /** The app abbreviates the home folder to ~. */
  const folder = (s: string) => (mac ? s.replace(/^\/Users\/me/, '~') : shortPath(s));
  const label = (text: string) => buttonLabel(platform, text);
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const b = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
  const others = $derived(backups.filter((x) => x !== b));
  const nowMs = $derived(store.now.getTime());
  const bb = $derived(b?.destination === 'backblaze');
  const paused = $derived(!!b && !!backupsView.paused[b.name]);
  const problems = $derived(b ? backupProblems(b) : []);
  let selectedFolder = $state<string | null>(null);
  let removingFolder = $state<string | null>(null);
  $effect.pre(() => { void b?.name; untrack(() => (selectedFolder = null)); });
  /** The system open panel, simulated: adds a folder not already in the list. */
  const pickable = ['~/Desktop', '~/Downloads', '~/Music', '/Volumes/Photos SSD'];
  function addFolder() {
    if (!b) return;
    const next = pickable.find((f) => !b.sources.includes(f));
    if (next) store.foldersSaved([...b.sources, next], b.name);
  }
  $effect.pre(() => {
    const name = b?.name;
    if (name) untrack(() => store.showExclusionsOf(name));
  });
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape') backupsView.removing = false; }} />

<!-- A key that was shown but never confirmed has to be findable from here, not only the menu. -->
{#snippet pendingKey()}
  {#if store.pendingKey}
    <p class="pending"><Icon name="alert-triangle" size={14} /><span>Your recovery key hasn’t been saved yet</span>
      <button class="btn" onclick={() => onsetup?.(null)}>{label('Show Recovery Key…')}</button></p>
  {/if}
{/snippet}

<div class="tab">
  <section>
    {#if !b}
      <div class="empty">
        <Icon name="hard-drive" size={36} />
        <strong>No backups</strong>
        {@render pendingKey()}
        <div class="choices">
          <button class="btn" class:primary={!mac} onclick={() => onsetup?.(null)}>{label('Set Up Glaze…')}</button>
          <button class="btn" onclick={() => store.openLogs()}>{label('Open Logs…')}</button>
        </div>
      </div>
    {:else}
      <div class="scroll">
          {@render pendingKey()}
          {#if problems.length}
            <dl class="gap">
              {#each problems as t (t)}<div class="problem"><Icon name="alert-triangle" size={14} /><dt>{t}</dt></div>{/each}
            </dl>
          {/if}
          <h3>Destination</h3>
          <dl>
            {#if platform === 'windows'}
              <div><dt>Type</dt><dd>{bb ? 'Backblaze' : `Glaze server · ${destinationName(b)}`}</dd></div>
            {:else}
              <div><dt>Type</dt><dd>{bb ? 'Backblaze' : 'Glaze server'}</dd></div>
              {#if !bb}<div><dt>Server</dt><dd>{destinationName(b)}</dd></div>{/if}
            {/if}
            <div><dt>Account</dt><dd>{b.account ?? '—'}</dd></div>
            <div><dt>{bb ? 'Last upload' : 'Last backup'}</dt><dd>{paused ? 'Paused' : backupDetailLine(b, nowMs).replace(/^(Backed up|Uploaded) /, '')}</dd></div>
            {#if !bb}
              <div><dt>Recovery key</dt><dd><button class="btn" onclick={() => onsetup?.('new-key')}>{label('New Recovery Key…')}</button></dd></div>
            {/if}
            <div><dt>Logs</dt><dd><button class="btn" onclick={() => store.openLogs()}>{label('Open Logs…')}</button></dd></div>
            {#if platform === 'windows'}
              <div><dt>Copy to another destination<small>Back up the same folders somewhere else too.</small></dt><dd><button class="btn" onclick={() => onadd?.(b.name)}>Copy…</button></dd></div>
            {:else}
              <div><button class="btn" onclick={() => onadd?.(b.name)}>Copy to Another Destination…</button></div>
            {/if}
          </dl>

          {#if platform === 'windows'}<h3>Schedule</h3>{/if}
          {#if !mac}
          <dl class="gap sched">
            <div>
              <dt>{platform === 'windows' ? 'Back up' : 'Schedule'} <em>Future</em></dt>
              <dd><Select value={backupsView.schedule[b.name] ?? 'continuous'} onchange={(v) => (backupsView.schedule[b.name] = v as 'continuous' | 'daily' | 'manual')} options={[
                { value: 'continuous', label: 'Continuously' }, { value: 'daily', label: 'Once a day' }, { value: 'manual', label: 'Manually' },
              ]} /></dd>
            </div>
            <div>
              <dt>Pause this backup <em>Future</em></dt>
              <dd><Toggle checked={paused} label="Pause this backup" onchange={(v) => (backupsView.paused[b.name] = v)} /></dd>
            </div>
          </dl>
          {/if}

          <h3>Folders</h3>
          <!-- An editable list like System Settings': + chooses folders, − removes the selected one; each change is saved at once (`sources set`). -->
          {#if platform === 'windows' && b.sources.length}
            <!-- WinUI SettingsExpander: a card per folder inside it, each with a Remove button; Add folder… is the expander's own control. -->
            <Expander title="Folders in this backup" icon="folder">
              {#snippet trailing()}<button class="btn" onclick={addFolder}>Add folder…</button>{/snippet}
              {#each b.sources as s (s)}
                {@const also = alsoIn(s, others)}
                <Row nested title={shortPath(s)} subtitle={also || undefined}>
                  {#snippet trailing()}
                    <button class="btn" disabled={b.sources.length <= 1} title={b.sources.length <= 1 ? 'A backup needs at least one folder.' : undefined} onclick={() => (removingFolder = s)}>Remove</button>
                  {/snippet}
                </Row>
              {/each}
            </Expander>
            <p class="foot">{bb ? 'Glaze uploads these folders. Changes apply to the next upload.' : 'Glaze backs up these folders. Changes apply to your next backup.'}{#if b.sources.length <= 1}{' '}A backup needs at least one folder.{/if}</p>
          {:else if b.sources.length}
            <ul class="folders" role="listbox" aria-label="Folders in this backup">
              {#each b.sources as s (s)}
                {@const also = alsoIn(s, others)}
                <li class="folder" class:sel={selectedFolder === s} role="option" aria-selected={selectedFolder === s}>
                  <button class="pick" onclick={() => (selectedFolder = s)}>
                    <Icon name={s.startsWith('/Volumes/') ? 'hard-drive' : 'folder'} size={16} />
                    <span>{folder(s)}{#if also}<small>{also}</small>{/if}</span>
                  </button>
                </li>
              {/each}
            </ul>
            <div class="bar">
              <button class="sq" aria-label="Add Folder" title="Add Folder…" onclick={addFolder}><Icon name="plus" size={13} /></button>
              <button class="sq" aria-label="Remove Folder" title={b.sources.length <= 1 ? 'A backup needs at least one folder.' : 'Remove Folder…'} disabled={!selectedFolder || b.sources.length <= 1} onclick={() => (removingFolder = selectedFolder)}><Icon name="minus" size={13} /></button>
            </div>
            <p class="foot">{bb ? 'Glaze uploads these folders. Changes apply to the next upload.' : 'Glaze backs up these folders. Changes apply to your next backup.'}{#if b.sources.length <= 1}{' '}A backup needs at least one folder.{/if}</p>
          {:else}
            <dl>
              <div><dt>No folders chosen</dt></div>
              <div><button class="btn" onclick={() => onsetup?.('finish')}>{label('Choose Folders…')}</button></div>
            </dl>
          {/if}
          {#if !mac}
            <h3>Exclusions</h3>
            <p class="foot top">These apply to “{b.name}” only.</p>
            <div class="exclusions">{#key b.name}<ExclusionsPane embedded upload={bb} />{/key}</div>
          {/if}
          {#if platform === 'windows'}
            <dl class="gap"><div><dt>Remove this backup<small>Files already uploaded stay where they are.</small></dt><dd><button class="btn" onclick={() => (backupsView.removing = true)}>Remove backup</button></dd></div></dl>
          {:else if mac}
            <dl class="gap"><div><button class="btn destructive" onclick={() => (backupsView.removing = true)}>Remove Backup…</button></div></dl>
          {:else}
            <div class="actions"><button class="btn destructive" onclick={() => (backupsView.removing = true)}>Remove Backup…</button></div>
          {/if}
      </div>
    {/if}
  </section>

  {#if removingFolder && b}
    <div class="scrim" use:modal>
      <div class="alert" role="alertdialog" aria-modal="true" aria-label="Stop backing up this folder?">
        <strong>Stop {bb ? 'uploading' : 'backing up'} this folder?</strong>
        <p>Glaze stops {bb ? 'uploading' : 'backing up'} “{folder(removingFolder)}” to {destinationName(b)}. Files already uploaded stay there.</p>
        <button class="danger" onclick={() => { store.foldersSaved(b.sources.filter((x) => x !== removingFolder), b.name); selectedFolder = null; removingFolder = null; }}>Remove</button>
        <button class="cancel" data-focus onclick={() => (removingFolder = null)}>Cancel</button>
      </div>
    </div>
  {/if}

  {#if backupsView.removing && b}
    <div class="scrim" use:modal>
      <div class="alert" role="alertdialog" aria-modal="true" aria-label="Remove backup">
        <strong>Remove “{b.name}”?</strong>
        <p>
          Glaze stops {bb ? 'uploading' : 'backing up'} these folders to {destinationName(b)}. Files already uploaded stay there.
          {#if b.recovery === 'ready'}To get them back later you’ll need your sign-in and recovery key.
          {:else if !bb}This backup has no recovery key, so you may not be able to get them back afterwards.{/if}
        </p>
        <button class="danger" onclick={() => { store.removeBackup(b.name); delete backupsView.paused[b.name]; delete backupsView.schedule[b.name]; backupsView.selected = null; backupsView.removing = false; }}>Remove</button>
        <button class="cancel" data-focus onclick={() => (backupsView.removing = false)}>Cancel</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .tab { height: 100%; display: flex; padding: 0 24px 20px; box-sizing: border-box; color: var(--text); }
  button { font: inherit; color: inherit; cursor: default; }
  small { display: block; font-size: 11px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  section { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 12px; }
  h3 { margin: 22px 0 8px; font-size: 13px; font-weight: 600; }
  h3:first-child { margin-top: 4px; }
  .exclusions { display: flex; flex-direction: column; gap: 18px; }
  .scroll { flex: 1; overflow: auto; }
  .problem > :global(.g-icon) { color: var(--warn); flex: none; }
  dl { margin: 0; border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--separator); padding: 0 12px; }
  dl.gap { margin-top: 14px; }
  dl > div { display: flex; align-items: center; gap: 10px; min-height: 36px; font-size: 13px; }
  dl > div + div { border-top: 1px solid var(--separator); }
  dt { flex: 1; min-width: 0; }
  dd { margin: 0; color: var(--text-2); }
  em { margin-left: 6px; font-style: normal; font-size: 10px; font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--warn); }
  .folders { margin: 0; padding: 0; list-style: none; border-radius: var(--r-md) var(--r-md) 0 0; background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--separator); }
  .folder + .folder { border-top: 1px solid var(--separator); }
  .folder .pick { display: flex; align-items: center; gap: 10px; width: 100%; padding: 6px 12px; border: 0; background: none; text-align: left; font-size: 13px; }
  .folder .pick :global(.g-icon) { color: var(--accent); flex: none; }
  .folder.sel .pick { background: var(--accent); color: var(--accent-text); }
  .folder.sel .pick :global(.g-icon), .folder.sel small { color: inherit; }
  .bar { display: flex; gap: 1px; padding: 0 6px; height: 24px; align-items: center; border-radius: 0 0 var(--r-md) var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--separator); }
  .sq { width: 24px; height: 20px; display: grid; place-items: center; border: 0; background: none; color: var(--text); }
  .sq:disabled { opacity: .35; }
  .foot { margin: 6px 0 0; font-size: 11px; color: var(--text-2); }
  .foot.top { margin: 0 0 10px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 12px; }
  .pending { display: flex; align-items: center; gap: 8px; margin: 4px 0 0; padding: 6px 12px; border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--separator); font-size: 13px; }
  .pending span { flex: 1; }
  .pending :global(.g-icon) { color: var(--warn); flex: none; }
  .btn { color: var(--text); font-size: 13px; padding: 5px 14px; border: 0; border-radius: 999px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); }
  .btn.primary { background: var(--accent); color: var(--accent-text); box-shadow: none; }
  .btn.destructive { color: var(--error); }
  .empty { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; color: var(--text-2); }
  .choices { display: flex; flex-direction: column; align-items: center; gap: 12px; }
  /* macOS grouped form: filled groups without borders, rounded-rectangle buttons, grey row icons. */
  :global(.p-macos) .tab { padding: 0 20px 20px; }
  :global(.p-macos) .choices { flex-direction: row; gap: 8px; }
  :global(.p-macos) dl, :global(.p-macos) .folders, :global(.p-macos) .bar { box-shadow: none; }
  :global(.p-macos) .bar { border-top: 1px solid var(--separator); }
  :global(.p-macos) .btn { border-radius: var(--r-sm); background: var(--bg-selected); box-shadow: none; }
  :global(.p-macos) .btn.primary { background: var(--accent); }
  :global(.p-macos) .folder:not(.sel) .pick :global(.g-icon) { color: var(--text-2); }
  /* Windows: each row is its own card, and buttons have square-ish corners. */
  :global(.p-windows) .tab { padding: 0 36px 28px; }
  :global(.p-windows) dl { background: none; box-shadow: none; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  :global(.p-windows) dl > div { min-height: 52px; padding: 0 16px; border: 0; border-radius: var(--r-md); background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); }
  :global(.p-windows) .btn, :global(.p-windows) .alert button { border-radius: 4px; }
  /* A Fluent Button: 32px, subtle fill, 1px border darker at the bottom edge. */
  :global(.p-windows) .btn { min-height: 32px; padding: 0 12px; font-size: 14px; border: 1px solid var(--control-border); border-bottom-color: var(--control-border-bottom); box-shadow: none; }
  :global(.p-windows) .btn:disabled { opacity: .5; }
  :global(.p-windows) dl > div { font-size: 14px; }
  :global(.p-windows) small { font-size: var(--fs-small); }
  :global(.p-windows) h3 { font-size: var(--fs-head); margin: 24px 1px 4px; }
  :global(.p-windows) h3:first-child { margin-top: 4px; }
  :global(.p-windows) dl.gap { margin-top: 24px; }
  :global(.p-windows) dl.sched { margin-top: 0; }
  :global(.p-windows) .foot { font-size: var(--fs-small); margin: 4px 1px 0; }
  :global(.p-windows) .foot.top { margin: 0 1px 12px; }
  :global(.p-windows) dt small { margin-top: 1px; }
  :global(.p-windows) dl > div:has(small) { min-height: 64px; }
  :global(.p-windows) .alert { width: 380px; border-radius: 8px; }
  /* ContentDialog: action first, Cancel last. AdwAlertDialog: Cancel first. Both side by side. */
  :global(.p-windows) .alert, :global(.p-linux) .alert { display: grid; grid-template-columns: 1fr 1fr; width: 380px; }
  :global(.p-windows) .alert > :not(button), :global(.p-linux) .alert > :not(button) { grid-column: 1 / -1; }
  :global(.p-linux) .alert > :not(button) { order: -2; }
  :global(.p-linux) .alert .cancel { order: -1; background: var(--bg-selected); color: var(--text); }
  /* Linux: libadwaita boxed lists. */
  :global(.p-linux) .tab { padding: 0 12px 24px; }
  :global(.p-linux) dl { box-shadow: 0 0 0 1px var(--border), 0 1px 3px rgba(0,0,6,.06); }
  :global(.p-linux) dl > div { min-height: 50px; }
  :global(.p-linux) h3 { font-weight: 700; }
  :global(.p-linux) .btn { border-radius: 8px; font-weight: 700; box-shadow: none; }
  :global(.p-linux) .alert button { border-radius: 8px; font-weight: 700; }
  .scrim { position: absolute; inset: 0; z-index: 1; display: grid; place-items: center; background: rgba(0,0,0,.25); }
  .alert { width: 300px; padding: 20px; border-radius: 18px; background: var(--bg-window); box-shadow: var(--shadow-window); display: flex; flex-direction: column; gap: 8px; }
  .alert p { margin: 0 0 6px; font-size: 12px; color: var(--text-2); }
  .alert button { padding: 6px 0; border: 0; border-radius: 999px; background: var(--bg-selected); font-size: 13px; }
  .alert button.danger { color: var(--error); }
</style>
