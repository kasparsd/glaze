<script lang="ts">
  /**
   * Design (Future): the pane for the backup selected in the Settings sidebar. Standard components when
   * built: one grouped `Form` with a `Section` each for Destination, Folders and Exclusions, and an
   * alert that confirms removal.
   */
  import { untrack } from 'svelte';
  import { Icon, Select, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { buttonLabel, osText, usePlatform } from '../../model/platform';
  import { modal } from '../../ui/modal';
  import { backupsView } from '../../model/backups.svelte';
  import { alsoIn, backupDetailLine, backupProblems, destinationName, shortPath } from '../../model/contract';
  import type { Purpose } from '../../model/setup.svelte';
  import ExclusionsPane from './ExclusionsPane.svelte';

  let { onadd, onsetup }: { onadd?: (copyFrom?: string) => void; onsetup?: (mode: Purpose | null) => void } = $props();

  const platform = usePlatform();
  const label = (text: string) => buttonLabel(platform, text);
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const b = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
  const others = $derived(backups.filter((x) => x !== b));
  const nowMs = $derived(store.now.getTime());
  const bb = $derived(b?.destination === 'backblaze');
  const paused = $derived(!!b && !!backupsView.paused[b.name]);
  const problems = $derived(b ? backupProblems(b) : []);
  $effect.pre(() => {
    const name = b?.name;
    if (name) untrack(() => store.showExclusionsOf(name));
  });
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape') backupsView.removing = false; }} />

<!-- A key that was shown but never confirmed has to be findable from here, not only the menu. -->
{#snippet pendingKey()}
  {#if store.pendingKey}
    <p class="pending"><Icon name="alert-triangle" size={14} />Your recovery key hasn’t been saved yet.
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
        <button class="btn primary" onclick={() => onsetup?.(null)}>{label('Set Up Glaze…')}</button>
      </div>
    {:else}
      <div class="scroll">
          {@render pendingKey()}
          <h3>Destination</h3>
          <p class="state">
            <Icon name={paused ? 'pause-circle' : problems.length ? 'alert-triangle' : bb ? 'info' : b.last_backup_at ? 'check-circle' : 'clock'} size={15}
              class={paused ? 'blue' : problems.length ? 'warn' : !bb && b.last_backup_at ? 'ok' : 'blue'} />
            {paused ? 'Paused' : backupDetailLine(b, nowMs)}
          </p>
          {#each problems as t (t)}<p class="problem">{t}</p>{/each}
          <dl>
            <div><dt>Type</dt><dd>{bb ? 'Backblaze (experimental)' : 'Glaze server'}</dd></div>
            {#if !bb}<div><dt>Server</dt><dd>{destinationName(b)}</dd></div>{/if}
            <div><dt>Account</dt><dd>{b.account ?? '—'}</dd></div>
          </dl>
          {#if bb}<p class="foot">Runs alongside the Backblaze app, which keeps protecting {osText(platform, 'this Mac')}.</p>{/if}

          <dl class="gap">
            <div>
              <dt>Schedule <em>Future</em></dt>
              <dd><Select value={backupsView.schedule[b.name] ?? 'continuous'} onchange={(v) => (backupsView.schedule[b.name] = v as 'continuous' | 'daily' | 'manual')} options={[
                { value: 'continuous', label: 'Continuously' }, { value: 'daily', label: 'Once a day' }, { value: 'manual', label: 'Manually' },
              ]} /></dd>
            </div>
            <div>
              <dt>Pause this backup <em>Future</em></dt>
              <dd><Toggle checked={paused} label="Pause this backup" onchange={(v) => (backupsView.paused[b.name] = v)} /></dd>
            </div>
            {#if !bb}
              <div><dt>Recovery key</dt><dd><button class="btn" onclick={() => onsetup?.('new-key')}>{label('New Recovery Key…')}</button></dd></div>
            {/if}
          </dl>

          <div class="actions">
            <button class="btn" onclick={() => onadd?.(b.name)}>{platform === 'windows' ? 'Copy to another destination' : 'Copy to Another Destination…'}</button>
            <!-- macOS removes with − under the sidebar; Windows and Linux have the button on the page. -->
            {#if platform !== 'macos'}<button class="btn" onclick={() => (backupsView.removing = true)}>{platform === 'windows' ? 'Remove backup' : 'Remove Backup…'}</button>{/if}
          </div>
          <h3>Folders</h3>
          <dl>
            {#each b.sources as s (s)}
              {@const also = alsoIn(s, others)}
              <div class="folder">
                <Icon name={s.startsWith('/Volumes/') ? 'hard-drive' : 'folder'} size={16} />
                <dt>{shortPath(s)}{#if also}<small>{also}</small>{/if}</dt>
              </div>
            {:else}
              <div><dt>No folders chosen yet</dt></div>
            {/each}
          </dl>
          <div class="actions">
            <button class="btn" onclick={() => onsetup?.('edit-folders')}>{label(b.sources.length ? 'Change Folders…' : 'Choose Folders…')}</button>
          </div>
          <h3>Exclusions</h3>
          <p class="foot top">These apply to “{b.name}” only.</p>
          <div class="exclusions">{#key b.name}<ExclusionsPane embedded upload={bb} />{/key}</div>
      </div>
    {/if}
  </section>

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
        <button class="primary cancel" data-focus onclick={() => (backupsView.removing = false)}>Cancel</button>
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
  .state { display: flex; align-items: center; gap: 7px; margin: 0 0 10px; font-size: 13px; color: var(--text-2); }
  .state :global(.ok) { color: var(--ok); }
  .state :global(.warn) { color: var(--warn); }
  .problem { margin: -4px 0 10px 22px; font-size: 12px; color: var(--text-2); }
  .state :global(.blue) { color: var(--accent); }
  dl { margin: 0; border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--separator); padding: 0 12px; }
  dl.gap { margin-top: 14px; }
  dl > div { display: flex; align-items: center; gap: 10px; min-height: 36px; font-size: 13px; }
  dl > div + div { border-top: 1px solid var(--separator); }
  dt { flex: 1; min-width: 0; }
  dd { margin: 0; color: var(--text-2); }
  em { margin-left: 6px; font-style: normal; font-size: 10px; font-weight: 600; text-transform: uppercase; letter-spacing: .04em; color: var(--warn); }
  .folder > :global(.g-icon) { color: var(--accent); flex: none; }
  .folder dt { padding: 5px 0; }
  .foot { margin: 6px 0 0; font-size: 11px; color: var(--text-2); }
  .foot.top { margin: 0 0 10px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 12px; }
  .pending { display: flex; align-items: center; gap: 7px; margin: 0 0 10px; font-size: 13px; }
  .pending :global(.g-icon) { color: var(--warn); flex: none; }
  .btn { color: var(--text); font-size: 13px; padding: 5px 14px; border: 0; border-radius: 999px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); }
  .btn.primary { background: var(--accent); color: var(--accent-text); box-shadow: none; }
  .empty { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; color: var(--text-2); }
  /* Windows: each row is its own card, and buttons have square-ish corners. */
  :global(.p-windows) .tab { padding: 0 36px 28px; }
  :global(.p-windows) dl { background: none; box-shadow: none; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  :global(.p-windows) dl > div { min-height: 52px; padding: 0 16px; border: 0; border-radius: var(--r-md); background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); }
  :global(.p-windows) .btn, :global(.p-windows) .alert button { border-radius: 4px; }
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
  .alert button.primary { background: var(--accent); color: var(--accent-text); }
  .alert button.danger { color: var(--error); }
</style>
