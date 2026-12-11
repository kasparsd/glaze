<script lang="ts">
  /**
   * Design (Future): Settings › Backups, laid out like Mail's Accounts tab. Standard components when
   * built: a `List` of backups with + and − under it, and for the selected one a segmented `Picker`
   * over grouped `Form`s (Destination, Folders, Exclusions). An alert confirms removal.
   */
  import { untrack } from 'svelte';
  import { Icon, Segmented, Select, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { backupsView } from '../../model/backups.svelte';
  import { alsoIn, backupDetailLine, backupProblems, destinationName, shortPath } from '../../model/contract';
  import type { Purpose } from '../../model/setup.svelte';
  import ExclusionsPane from './ExclusionsPane.svelte';

  let { onadd, onsetup }: { onadd?: (copyFrom?: string) => void; onsetup?: (mode: Purpose | null) => void } = $props();

  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const b = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
  const others = $derived(backups.filter((x) => x !== b));
  const nowMs = $derived(store.now.getTime());
  const bb = $derived(b?.destination === 'backblaze');
  const paused = $derived(!!b && !!backupsView.paused[b.name]);
  const problems = $derived(b ? backupProblems(b) : []);
  let confirming = $state(false);

  $effect.pre(() => {
    const name = b?.name;
    if (name) untrack(() => store.showExclusionsOf(name));
  });

  const add = () => (backups.length ? onadd?.() : onsetup?.(null));
</script>

<div class="tab">
  <aside>
    <nav aria-label="Backups">
      {#each backups as x (x.name)}
        <button class:sel={x === b} onclick={() => (backupsView.selected = x.name)}>
          <Icon name={x.destination === 'backblaze' ? 'cloud' : 'server'} size={16} />
          <span><strong>{x.name}</strong><small>{backupsView.paused[x.name] ? 'Paused' : destinationName(x)}</small></span>
          {#if backupProblems(x).length}<Icon name="alert-triangle" size={13} class="warn" />{/if}
        </button>
      {/each}
    </nav>
    <div class="addremove">
      <button aria-label="Add Backup" title="Add Backup…" onclick={add}>+</button>
      <button aria-label="Remove Backup" title="Remove Backup…" disabled={!b} onclick={() => (confirming = true)}>−</button>
    </div>
  </aside>

  <section>
    {#if !b}
      <div class="empty">
        <Icon name="hard-drive" size={36} />
        <strong>No backups</strong>
        <button class="btn primary" onclick={add}>Set Up Glaze…</button>
      </div>
    {:else}
      <div class="seg">
        <Segmented value={backupsView.tab} onchange={(v) => (backupsView.tab = v)} options={[
          { value: 'destination', label: 'Destination' }, { value: 'folders', label: 'Folders' }, { value: 'exclusions', label: 'Exclusions' },
        ]} />
      </div>
      <div class="scroll">
        {#if backupsView.tab === 'destination'}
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
          {#if bb}<p class="foot">Runs alongside the Backblaze app, which keeps protecting this Mac.</p>{/if}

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
              <div><dt>Recovery key</dt><dd><button class="btn" onclick={() => onsetup?.('new-key')}>New Recovery Key…</button></dd></div>
            {/if}
          </dl>

          <div class="actions">
            <button class="btn" onclick={() => onadd?.(b.name)}>Copy to Another Destination…</button>
          </div>
        {:else if backupsView.tab === 'folders'}
          <dl>
            {#each b.sources as s (s)}
              {@const also = alsoIn(s, others)}
              <div class="folder">
                <Icon name={s.startsWith('/Volumes/') ? 'hard-drive' : 'folder'} size={16} />
                <dt>{shortPath(s)}{#if also}<small>{also}</small>{/if}</dt>
              </div>
            {/each}
          </dl>
          <div class="actions">
            <button class="btn" onclick={() => onsetup?.('edit-folders')}>Change Folders…</button>
          </div>
        {:else}
          <p class="foot top">These apply to “{b.name}” only.</p>
          {#key b.name}<ExclusionsPane />{/key}
        {/if}
      </div>
    {/if}
  </section>

  {#if confirming && b}
    <div class="scrim">
      <div class="alert" role="alertdialog" aria-label="Remove backup">
        <strong>Remove “{b.name}”?</strong>
        <p>
          Glaze stops {bb ? 'uploading' : 'backing up'} these folders to {destinationName(b)}. Files already uploaded stay there.
          {#if b.recovery === 'ready'}To get them back later you’ll need your sign-in and recovery key.
          {:else if !bb}This backup has no recovery key, so you may not be able to get them back afterwards.{/if}
        </p>
        <button class="danger" onclick={() => { store.removeBackup(b.name); delete backupsView.paused[b.name]; delete backupsView.schedule[b.name]; backupsView.selected = null; confirming = false; }}>Remove</button>
        <button class="primary" onclick={() => (confirming = false)}>Cancel</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .tab { height: 100%; display: flex; gap: 14px; padding: 0 16px 16px; box-sizing: border-box; color: var(--text); }
  button { font: inherit; color: inherit; cursor: default; }
  aside { width: 190px; flex: none; display: flex; flex-direction: column; border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--separator); overflow: hidden; }
  nav { flex: 1; overflow: auto; display: flex; flex-direction: column; gap: 2px; padding: 6px; }
  nav button { display: flex; align-items: center; gap: 9px; padding: 6px 8px; border: 0; border-radius: 8px; background: none; text-align: left; }
  nav button.sel { background: var(--bg-selected); }
  nav button > :global(.g-icon) { flex: none; color: var(--accent); }
  nav button > :global(.g-icon.warn) { color: var(--warn); }
  nav span { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  nav strong { font-size: 13px; font-weight: 500; }
  .addremove { display: flex; border-top: 1px solid var(--separator); padding: 2px 4px; }
  .addremove button { width: 26px; height: 22px; border: 0; background: none; font-size: 16px; line-height: 1; }
  .addremove button:disabled { opacity: .35; }
  small { display: block; font-size: 11px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  section { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 12px; }
  .seg { display: flex; justify-content: center; }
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
  .actions { display: flex; justify-content: flex-end; margin-top: 12px; }
  .btn { font-size: 13px; padding: 5px 14px; border: 0; border-radius: 999px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); }
  .btn.primary { background: var(--accent); color: var(--accent-text); box-shadow: none; }
  .empty { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; color: var(--text-2); }
  .scrim { position: absolute; inset: 0; z-index: 1; display: grid; place-items: center; background: rgba(0,0,0,.25); }
  .alert { width: 300px; padding: 20px; border-radius: 18px; background: var(--bg-window); box-shadow: var(--shadow-window); display: flex; flex-direction: column; gap: 8px; }
  .alert p { margin: 0 0 6px; font-size: 12px; color: var(--text-2); }
  .alert button { padding: 6px 0; border: 0; border-radius: 999px; background: var(--bg-selected); font-size: 13px; }
  .alert button.primary { background: var(--accent); color: var(--accent-text); }
  .alert button.danger { color: var(--error); }
</style>
