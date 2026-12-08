<script lang="ts">
  /** First run: Sign in, Full Disk Access, Open at Login, then the first backup. */
  import { Button, Icon, Logo, Toggle } from '../../ui';
  import SignIn from '../../screens/settings/SignIn.svelte';
  import { store } from '../../model/store.svelte';
  import { label, sourceLabel, sourcePath } from '../../model/platform';
  import * as f from '../../model/format';
  import type { Target } from '../../screens/settings/panes';

  let { open }: { open: (t: Target) => void } = $props();

  const steps = ['Sign In', 'Full Disk Access', 'Open at Login', 'Choose What to Back Up'];
  let step = $state(0);
  let fdaOpened = $state(false);
  let fdaGranted = $state(false);
  let atLogin = $state(true);

  const sources = $derived(store.sourcesOn('macos').filter((s) => s.included));
  const canContinue = $derived(step !== 0 || store.signedIn);
  const last = $derived(step === steps.length - 1);

  function next() {
    if (!canContinue) return;
    if (last) { store.backUpNow(); open('overview'); }
    else step += 1;
  }
  const back = () => { if (step > 0) step -= 1; };
  function key(e: KeyboardEvent) {
    if (e.key === 'Enter' && !(e.target instanceof HTMLButtonElement)) { e.preventDefault(); next(); }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<div class="win" role="dialog" aria-label="Set Up Glaze" tabindex="0" onkeydown={key}>
  <header><div class="lights"><span class="r"></span><span class="y off"></span><span class="g off"></span></div></header>
  <div class="body">
    {#if step === 0}
      {#if store.signedIn}
        <div class="page">
          <Logo size={56} />
          <h2>Welcome to Glaze</h2>
          <p>Signed in as <strong>{store.account.email}</strong>. Continue to finish setting up this Mac.</p>
          <Button variant="plain" onclick={() => store.signOut()}>{label('macos', 'Use a different account')}</Button>
        </div>
      {:else}
        <SignIn />
      {/if}
    {:else if step === 1}
      <div class="page">
        <h2>Allow Full Disk Access</h2>
        <p>macOS keeps Mail, Messages, Safari and some Library folders private. Without Full Disk Access, Glaze can’t read them and your backup will have gaps.</p>
        <Button variant={fdaOpened ? 'secondary' : 'primary'} onclick={() => (fdaOpened = true)}>{label('macos', 'Open System Settings…')}</Button>
        {#if fdaOpened}
          <div class="pane" aria-label="Privacy &amp; Security, Full Disk Access">
            <div class="crumb"><Icon name="chevron-left" size={11} /><Icon name="chevron-right" size={11} /><strong>Full Disk Access</strong><span>Privacy &amp; Security</span></div>
            <ul>
              <li><span class="app"><Icon name="search" size={12} /></span>Finder Helper<span class="sp"></span><Toggle checked label="Finder Helper" /></li>
              <li class:hl={true}><span class="app g"><Logo size={18} /></span>Glaze<span class="sp"></span><Toggle checked={fdaGranted} onchange={(v) => (fdaGranted = v)} label="Glaze" /></li>
            </ul>
          </div>
          <p class="note">{fdaGranted ? 'Glaze has Full Disk Access.' : 'Turn on Glaze in the list, or drag it in with the + button. You can skip this and grant it later.'}</p>
        {/if}
      </div>
    {:else if step === 2}
      <div class="page">
        <h2>Open Glaze at Login</h2>
        <p>Glaze runs quietly in the menu bar so backups continue after a restart.</p>
        <div class="row"><span>Open at Login</span><Toggle checked={atLogin} onchange={(v) => (atLogin = v)} label="Open at Login" /></div>
        <p class="note">Glaze appears under Login Items in System Settings › General. You can turn it off there at any time.</p>
      </div>
    {:else}
      <div class="page">
        <h2>Choose What to Back Up</h2>
        <p>Glaze starts with these. You can change them later in Settings › Folders &amp; Drives.</p>
        <ul class="sources">
          {#each sources as s (s.id)}
            <li>
              <Icon name={s.kind === 'home' ? 'home' : s.kind === 'cloud' ? 'cloud' : 'hard-drive'} size={16} />
              <div><strong>{sourceLabel('macos', s)}</strong><span>{sourcePath('macos', s)}</span></div>
              <em>{f.bytes(s.bytes)}</em>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  </div>
  <footer>
    <div class="dots" aria-label="Step {step + 1} of {steps.length}: {steps[step]}">
      {#each steps as s, i (s)}<span class:on={i === step} class:done={i < step} title={s}></span>{/each}
    </div>
    <div class="btns">
      {#if step > 0}<Button onclick={back}>{label('macos', 'Back')}</Button>{/if}
      <!-- While signing in, the form has its own Continue; a second one would compete. -->
      {#if canContinue}<Button variant="primary" onclick={next}>{last ? label('macos', 'Start Backup') : label('macos', 'Continue')}</Button>{/if}
    </div>
  </footer>
</div>

<style>
  .win { width: 540px; height: 500px; display: flex; flex-direction: column; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-window); color: var(--text); outline: none; }
  header { height: 28px; flex: none; }
  .lights { display: flex; gap: 8px; padding: 8px 14px; }
  .lights span { width: 12px; height: 12px; border-radius: 50%; }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  .lights .off { background: var(--text-3); opacity: .5; }
  .body { flex: 1; overflow: auto; padding: 8px 44px 0; display: flex; flex-direction: column; justify-content: center; }
  .page { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 12px; }
  h2 { margin: 4px 0 0; font-size: 20px; font-weight: 600; }
  p { margin: 0; color: var(--text-2); max-width: 400px; }
  .note { font-size: var(--fs-small); }
  .pane { width: 360px; border-radius: 8px; background: var(--bg-content); box-shadow: 0 0 0 .5px var(--border), 0 4px 14px rgba(0,0,0,.12); overflow: hidden; text-align: left; }
  .crumb { display: flex; align-items: center; gap: 6px; padding: 8px 10px; border-bottom: .5px solid var(--separator); color: var(--text-2); font-size: var(--fs-small); }
  .crumb strong { color: var(--text); font-size: 12px; margin-left: 4px; }
  .pane ul { list-style: none; margin: 0; padding: 6px; }
  .pane li { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border-radius: 6px; }
  .pane li.hl { background: var(--accent-soft); }
  .app { width: 18px; height: 18px; border-radius: 4px; display: grid; place-items: center; background: var(--text-3); color: #fff; }
  .app.g { background: none; }
  .sp { flex: 1; }
  .row { display: flex; align-items: center; justify-content: space-between; width: 320px; padding: 10px 14px; border-radius: 8px; background: var(--bg-content); box-shadow: 0 0 0 .5px var(--border); }
  .sources { list-style: none; margin: 4px 0 0; padding: 0; width: 100%; border-radius: 8px; background: var(--bg-content); box-shadow: 0 0 0 .5px var(--border); text-align: left; }
  .sources li { display: flex; align-items: center; gap: 10px; padding: 9px 12px; }
  .sources li + li { border-top: .5px solid var(--separator); }
  .sources li div { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .sources span { font-size: var(--fs-small); color: var(--text-2); }
  .sources em { font-style: normal; color: var(--text-2); font-variant-numeric: tabular-nums; }
  footer { flex: none; display: flex; align-items: center; justify-content: space-between; padding: 14px 20px 16px; }
  .dots { display: flex; gap: 7px; }
  .dots span { width: 7px; height: 7px; border-radius: 50%; background: var(--text-3); }
  .dots .done { background: var(--text-2); }
  .dots .on { background: var(--accent); }
  .btns { display: flex; gap: 8px; }
</style>
