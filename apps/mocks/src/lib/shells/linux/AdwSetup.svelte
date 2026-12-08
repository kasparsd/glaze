<script lang="ts">
  /** First-run flow as an AdwCarousel: destination and sign in (shared flow), background permission, encryption key, folders, start. */
  import { Button, Icon, Logo } from '../../ui';
  import SetupDestination, { stepsFor, type SetupStep } from '../../screens/destination/SetupDestination.svelte';
  import { store } from '../../model/store.svelte';
  import { sourceLabel, sourcePath } from '../../model/platform';
  import * as f from '../../model/format';
  import type { Target } from '../../screens/settings/panes';

  let { open }: { open: (t: Target) => void } = $props();
  const platformTitles = ['Run in the background', 'Your encryption key', 'Your folders', 'Start backup'];
  // Carousel page 0 is the shared destination flow (choice, connect, sign in, name); it draws its own buttons.
  let page = $state(0);
  let dstep = $state<SetupStep>('destination');
  const kind = $derived(dstep === 'connect' || store.destination.kind === 'glaze' ? 'glaze' : 'backblaze');
  const destSteps = $derived(stepsFor(kind));
  const titles = $derived([...destSteps.map((s) => s.label), ...platformTitles]);
  const current = $derived(page === 0 ? Math.max(0, destSteps.findIndex((s) => s.id === dstep)) : destSteps.length + page - 1);
  let allowed = $state<boolean | null>(null);
  const sources = $derived(store.sourcesOn('linux').filter((s) => s.included));

  function start() {
    store.backUpNow();
    open('overview');
  }
</script>

<div class="win">
  <header><strong>Welcome to Glaze</strong><span class="close"><Icon name="x" size={12} /></span></header>
  <div class="car">
    <div class="track" style="transform: translateX(-{page * 100}%)">
      <section>
        <SetupDestination bind:step={dstep} oncomplete={() => (page = 1)} />
      </section>
      <section>
        <div class="center">
          <span class="badge"><Icon name="shield-check" size={30} /></span>
          <h2>Run in the background</h2>
          <p>Glaze backs up quietly while you work. GNOME will ask whether Glaze may run in the background. It then starts at login as a systemd user service.</p>
        </div>
        <div class="portal" role="dialog" aria-label="Background permission">
          <strong>Allow Glaze to run in the background?</strong>
          <span>Glaze will start when you log in and keep your files backed up.</span>
          <div class="pbtns">
            <button class:chosen={allowed === false} onclick={() => (allowed = false)}>Don’t allow</button>
            <button class="sug" class:chosen={allowed === true} onclick={() => (allowed = true)}>Allow</button>
          </div>
        </div>
        {#if allowed !== null}
          <p class="note">{allowed ? 'Allowed. Glaze runs as a systemd user service and shows its status in Quick Settings.' : 'Not allowed. Backups only run while the Glaze window is open. Change this in Settings › Apps.'}</p>
        {/if}
      </section>
      <section>
        <div class="center">
          <span class="badge"><Icon name="shield-check" size={30} /></span>
          <h2>Your encryption key</h2>
          <p>Glaze encrypts your files on this computer before they leave it. The key that unlocks them is stored only on this computer.</p>
          <p class="note">If you lose this computer, you won’t be able to restore this backup. Saving a recovery key is coming in a future version.</p>
        </div>
      </section>
      <section>
        <div class="center"><h2>Folders to back up</h2><p>Glaze will protect these. You can change them later in Preferences.</p></div>
        <ul class="list">
          {#each sources as s (s.id)}
            <li><Icon name={s.kind === 'home' ? 'home' : s.kind === 'drive' ? 'hard-drive' : 'folder'} size={18} />
              <span class="tt"><strong>{sourceLabel('linux', s)}</strong><small>{sourcePath('linux', s)}</small></span>
              <small>{f.bytes(s.bytes)}</small></li>
          {/each}
        </ul>
      </section>
      <section>
        <div class="center">
          <Logo size={56} />
          <h2>Ready to go</h2>
          <p>The first backup runs gently in the background, so you can keep working.</p>
          <button class="pill" onclick={start}>Start backup</button>
        </div>
      </section>
    </div>
  </div>
  <footer>
    <button class="nav" disabled={page === 0} onclick={() => (page === 1 ? ((page = 0), (dstep = 'name')) : page--)}>Back</button>
    <span class="dots" role="img" aria-label="Step {current + 1} of {titles.length}: {titles[current]}">
      {#each titles as t, i (t)}<span class="dot" class:on={i === current} title={t}></span>{/each}
    </span>
    <button class="nav" disabled={page === 0 || page === platformTitles.length} onclick={() => page++}>Next</button>
  </footer>
</div>

<style>
  .win { width: 600px; height: 600px; max-height: 100%; display: flex; flex-direction: column; border-radius: var(--r-lg); overflow: hidden; background: var(--bg-content); color: var(--text); box-shadow: var(--shadow-window); }
  header { height: 47px; flex: none; display: flex; align-items: center; justify-content: center; position: relative; }
  header .close { position: absolute; right: 10px; width: 24px; height: 24px; border-radius: 50%; background: var(--control-bg); display: grid; place-items: center; }
  .car { flex: 1; overflow: hidden; }
  .track { display: flex; height: 100%; transition: transform .3s ease; }
  section { flex: none; width: 100%; padding: 12px 40px; overflow: auto; display: flex; flex-direction: column; gap: 16px; }
  .center { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 10px; }
  h2 { margin: 4px 0 0; font-size: 24px; font-weight: 800; }
  p { margin: 0; color: var(--text-2); max-width: 440px; }
  .badge { width: 64px; height: 64px; border-radius: 50%; background: var(--accent-soft); color: var(--accent); display: grid; place-items: center; }
  .portal { margin: 0 auto; width: 360px; padding: 18px 18px 14px; border-radius: 16px; background: var(--popover-bg); box-shadow: var(--shadow-pop); display: flex; flex-direction: column; gap: 6px; text-align: center; }
  .portal span { color: var(--text-2); font-size: var(--fs-small); }
  .pbtns { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-top: 10px; }
  .pbtns button { height: 36px; border: 0; border-radius: 8px; background: var(--control-bg); color: inherit; font-weight: 700; cursor: default; }
  .pbtns .sug { background: var(--accent); color: var(--accent-text); }
  .pbtns .chosen { outline: 2px solid var(--accent); outline-offset: 2px; }
  .note { align-self: center; text-align: center; font-size: var(--fs-small); }
  .list { list-style: none; margin: 0; padding: 0; border-radius: var(--r-md); background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); }
  .list li { display: flex; align-items: center; gap: 12px; padding: 10px 14px; }
  .list li + li { border-top: 1px solid var(--separator); }
  .tt { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  small { color: var(--text-2); font-size: var(--fs-small); }
  .pill { margin-top: 10px; height: 44px; padding: 0 32px; border: 0; border-radius: 99px; background: var(--accent); color: var(--accent-text); font-weight: 700; font-size: 16px; cursor: default; }
  footer { height: 56px; flex: none; display: flex; align-items: center; justify-content: space-between; padding: 0 16px; }
  .nav { height: 34px; padding: 0 16px; border: 0; border-radius: 8px; background: var(--control-bg); color: inherit; font-weight: 700; cursor: default; }
  .nav:disabled { opacity: 0; pointer-events: none; }
  .dots { display: flex; gap: 8px; }
  .dot { width: 8px; height: 8px; padding: 0; border: 0; border-radius: 50%; background: var(--text-3); cursor: default; }
  .dot.on { background: var(--accent); }
</style>
