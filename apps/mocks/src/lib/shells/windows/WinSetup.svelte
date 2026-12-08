<script lang="ts">
  /** First run on Windows: destination and sign in (shared flow), tray icon, startup, encryption key, folders. */
  import { Button, Icon, Logo, Toggle } from '../../ui';
  import SetupDestination, { stepsFor, type SetupStep } from '../../screens/destination/SetupDestination.svelte';
  import { store } from '../../model/store.svelte';
  import { sourceLabel, sourcePath } from '../../model/platform';
  import * as f from '../../model/format';
  import type { Target } from '../../screens/settings/panes';

  let { open }: { open: (t: Target) => void } = $props();

  const platformSteps = ['Keep Glaze in view', 'Startup', 'Your encryption key', 'Folders'];
  // The destination flow (choice, connect, sign in, name) comes first and draws its own buttons.
  let inDest = $state(true);
  let dstep = $state<SetupStep>('destination');
  let step = $state(0); // index into platformSteps
  let startup = $state(true);
  let tray = $state(true);
  const sources = $derived(store.sourcesOn('windows'));
  const last = $derived(step === platformSteps.length - 1);

  const kind = $derived(dstep === 'connect' || store.destination.kind === 'glaze' ? 'glaze' : 'backblaze');
  const destSteps = $derived(stepsFor(kind));
  const steps = $derived([...destSteps.map((s) => s.label), ...platformSteps]);
  const current = $derived(inDest ? Math.max(0, destSteps.findIndex((s) => s.id === dstep)) : destSteps.length + step);

  function back() {
    if (step > 0) step -= 1;
    else { inDest = true; dstep = 'name'; }
  }
  function finish() { store.backUpNow(); open('overview'); }
</script>

<div class="win">
  <header class="titlebar">
    <Logo size={16} /><span class="title">Set up Glaze</span>
    <div class="caption">
      <span><Icon name="minus" size={14} /></span><span class="close"><Icon name="x" size={14} /></span>
    </div>
  </header>
  <div class="body">
    <ol class="steps" aria-label="Setup progress">
      {#each steps as s, i (s)}<li class:on={i === current} class:done={i < current} aria-current={i === current ? 'step' : undefined}>{s}</li>{/each}
    </ol>

    <section>
      {#if inDest}
        <SetupDestination bind:step={dstep} oncomplete={() => { inDest = false; step = 0; }} />
      {:else if step === 0}
        <h1>Keep Glaze in view</h1>
        <p class="lead">Windows hides new tray icons. To see your backup status at a glance, turn Glaze on in taskbar settings.</p>
        <div class="mini" aria-label="Taskbar settings, with Glaze turned on">
          <div class="crumbs">Settings <Icon name="chevron-right" size={10} /> Personalization <Icon name="chevron-right" size={10} /> Taskbar</div>
          <div class="sec">Other system tray icons</div>
          <div class="trow"><span class="ti"><Icon name="wifi" size={14} /></span><span>Network</span><Toggle checked label="Network" /></div>
          <div class="trow hl"><span class="ti"><Logo mono size={16} /></span><span>Glaze</span><Toggle checked={tray} onchange={(v) => (tray = v)} label="Glaze" /></div>
          <div class="trow"><span class="ti"><Icon name="battery" size={14} /></span><span>Power</span><Toggle checked label="Power" /></div>
        </div>
        <div><Button icon="external">Open taskbar settings</Button></div>
        <p class="fine">Opens <code>ms-settings:taskbar</code>.</p>
      {:else if step === 1}
        <h1>Start Glaze when I sign in</h1>
        <p class="lead">Glaze runs quietly in the background. It needs to be running to protect new and changed files.</p>
        <div class="card"><span>Start Glaze when I sign in</span><Toggle checked={startup} onchange={(v) => (startup = v)} label="Start Glaze when I sign in" /></div>
        <p class="fine">You can change this later in Settings › Apps › Startup.</p>
      {:else if step === 2}
        <h1>Your encryption key</h1>
        <p class="lead">Glaze encrypts your files on this computer before they leave it. The key that unlocks them is stored only on this computer.</p>
        <div class="card warn"><Icon name="shield-check" size={20} /><span>If you lose this computer, you won’t be able to restore this backup. Saving a recovery key is coming in a future version.</span></div>
      {:else}
        <h1>Folders to back up</h1>
        <p class="lead">Glaze will back up these. Change them any time in Settings.</p>
        <ul class="srcs">
          {#each sources as s (s.id)}
            <li class:off={!s.included}>
              <Icon name={s.kind === 'drive' ? 'hard-drive' : s.kind === 'cloud' ? 'cloud' : 'folder'} size={18} />
              <div><strong>{sourceLabel('windows', s)}</strong><span>{sourcePath('windows', s)}{s.note ? ` · ${s.note}` : ''}</span></div>
              <em>{s.included ? f.bytes(s.bytes) : 'Not included'}</em>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  </div>
  <!-- The destination steps have their own buttons; a second Next would compete. -->
  {#if !inDest}
    <footer>
      <Button onclick={back}>Back</Button>
      {#if last}
        <Button variant="primary" onclick={finish}>Start backup</Button>
      {:else}
        <Button variant="primary" onclick={() => (step += 1)}>Next</Button>
      {/if}
    </footer>
  {/if}
</div>

<style>
  .win { width: 720px; height: 540px; max-width: 100%; max-height: 100%; display: flex; flex-direction: column; border-radius: 8px; overflow: hidden; background: var(--bg-window); color: var(--text); box-shadow: var(--shadow-window); }
  .titlebar { height: 32px; display: flex; align-items: center; gap: 8px; padding-left: 12px; flex: none; }
  .title { font-size: 12px; }
  .caption { margin-left: auto; display: flex; align-self: stretch; }
  .caption span { width: 46px; display: grid; place-items: center; }
  .caption .close:hover { background: #c42b1c; color: #fff; }
  .body { flex: 1; display: flex; min-height: 0; }
  .steps { list-style: none; margin: 0; padding: 16px 12px; width: 190px; flex: none; display: flex; flex-direction: column; gap: 2px; }
  .steps li { position: relative; padding: 9px 12px; border-radius: 4px; color: var(--text-2); }
  .steps li.done { color: var(--text); }
  .steps li.on { background: var(--bg-selected); color: var(--text); font-weight: 600; }
  .steps li.on::before { content: ''; position: absolute; left: 0; top: 9px; bottom: 9px; width: 3px; border-radius: 3px; background: var(--accent); }
  section { flex: 1; overflow: auto; padding: 24px 32px; background: var(--bg-content); border-top-left-radius: 8px; box-shadow: -1px -1px 0 var(--border); display: flex; flex-direction: column; gap: 14px; }
  h1 { margin: 0; font-size: 28px; line-height: 36px; font-weight: 600; }
  .lead { margin: 0; color: var(--text-2); }
  .fine { margin: 0; font-size: var(--fs-small); color: var(--text-2); }
  code { font-family: ui-monospace, Consolas, monospace; }
  .mini { border: 1px solid var(--separator); border-radius: 8px; padding: 12px; display: flex; flex-direction: column; gap: 6px; background: var(--bg-group); }
  .crumbs { display: flex; align-items: center; gap: 6px; font-size: var(--fs-small); color: var(--text-2); }
  .sec { font-weight: 600; margin: 6px 0 2px; }
  .trow { display: flex; align-items: center; gap: 12px; padding: 8px 12px; border-radius: 4px; background: var(--bg-content); border: 1px solid var(--separator); }
  .trow span:nth-child(2) { flex: 1; }
  .trow.hl { outline: 2px solid var(--accent); outline-offset: 1px; }
  .ti { display: grid; place-items: center; width: 20px; }
  .card { display: flex; align-items: center; justify-content: space-between; padding: 14px 16px; border-radius: 4px; background: var(--bg-group); border: 1px solid var(--separator); }
  .card.warn { justify-content: flex-start; gap: 12px; color: var(--text); }
  .card.warn :global(svg) { flex: none; color: var(--accent); }
  .srcs { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .srcs li { display: flex; align-items: center; gap: 12px; padding: 10px 12px; border-radius: 4px; background: var(--bg-group); }
  .srcs li.off { opacity: .6; }
  .srcs div { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .srcs span { font-size: var(--fs-small); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .srcs em { font-style: normal; color: var(--text-2); font-variant-numeric: tabular-nums; }
  footer { display: flex; justify-content: flex-end; gap: 8px; padding: 12px 20px; flex: none; background: var(--bg-window); }
</style>
