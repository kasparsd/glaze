<script lang="ts">
  /**
   * The Full Disk Access step in the setup window. Headed like every setup page (symbol, title, help
   * text); the body depends on the option being compared in the lab. Option D is Implemented: the
   * `.fullDiskAccess` page of SetupView, a grouped `Form` with `LabeledContent` rows for the protected
   * places, numbered steps, a `ProgressView` while waiting, and no picture (snapshots
   * `setup-access-*`). The small picture of the setting in B is an informational graphic (AGENTS.md
   * rule 6) in the design only.
   */
  import { AppIcon, Icon } from '../../ui';
  import { access, blockedPlaces, blockedTotal, chosenFolders } from '../../model/access.svelte';

  let { onclose }: { onclose?: () => void } = $props();

  const o = $derived(access.option);
  const guided = $derived(o === 'guided');
  const nw = $derived(access.newFlow);
  const waiting = $derived(access.settingsOpen && access.detects && access.detected === access.grant && access.grant !== 'full');
  const full = $derived(access.detected === 'full');
  const partial = $derived(access.detected === 'folders');

  const head = $derived.by(() => {
    if (full) return { icon: 'check-circle', title: 'Glaze can read all your files', sub: access.context === 'takeover' ? 'Full Disk Access is on. Glaze can read the Backblaze app’s backup and every file it uploaded.' : 'Full Disk Access is on. Mail, Photos and your other protected files will be uploaded too.' };
    if (partial) return { icon: 'alert-triangle', title: 'Glaze can read some of your files', sub: `macOS lets Glaze read ${chosenFolders.join(', ')} only. Mail, Photos and Messages still can’t be uploaded.` };
    switch (access.context) {
      case 'takeover': return { icon: 'lock', title: 'Allow Full Disk Access', sub: 'The Backblaze app has Full Disk Access. To read its backup and carry on uploading the same files, Glaze needs it too.' };
      case 'setup': return { icon: 'lock', title: 'Allow Full Disk Access', sub: 'Your home folder includes Mail, Photos and other places macOS protects. Glaze needs Full Disk Access to upload them.' };
      case 'lost': return { icon: 'lock', title: 'Glaze needs Full Disk Access again', sub: 'macOS no longer lets Glaze read some of your files. This happens when the setting is turned off, or after Glaze is moved or replaced.' };
    }
  });

  /** Today’s wording (Strings.fullDiskAccessHint), kept as is for option A: on 27.3 it no longer matches. */
  const todayHint = 'In Privacy & Security → Full Disk Access, turn on Glaze. If Glaze isn’t listed, click + and choose Glaze from Applications.';

  const steps = $derived(nw
    ? [
      'Open System Settings, then click Full Disk Access.',
      'Click + and choose Glaze.',
      guided ? 'Click Bypass System Protections, then OK for each kind of data.' : 'Choose Bypass System Protections and confirm.',
      'Use Touch ID or your password.',
    ]
    : [
      'Open System Settings.',
      access.listed ? 'Turn on the switch next to Glaze.' : 'Click + under the list and choose Glaze in Applications.',
      'Use Touch ID or your password.',
    ]);
</script>

<div class="win" role="dialog" aria-label="Set Up Glaze">
  <div class="titlebar">
    <button class="close" aria-label="Close" onclick={() => onclose?.()}></button><span class="dot"></span><span class="dot"></span>
    <strong>Set Up Glaze</strong>
  </div>
  <div class="page">
    <header>
      <Icon name={head.icon} size={34} class={full ? 'done' : partial ? 'warn' : ''} />
      <h2>{head.title}</h2>
      <p>{head.sub}</p>
    </header>

    <div class="content">
      {#if full}
        <div class="group">
          {#each blockedPlaces as b (b.name)}
            <div class="line"><span class="what"><Icon name={b.icon} size={15} />{b.name}</span><span class="ok"><Icon name="check" size={13} />Readable</span></div>
          {/each}
        </div>
        {#if guided}<p class="note">Glaze restarted its background service, so you don’t need to quit anything.</p>{/if}
      {:else if access.skipped}
        <p class="note">Glaze uploads everything else now. {blockedTotal} wait until Full Disk Access is on; the menu bar says so and opens this page again.</p>
      {:else}
        <p class="section">{partial ? (guided ? 'Protected places' : 'Still can’t read') : 'Can’t read yet'}</p>
        <div class="group">
          {#each blockedPlaces as b (b.name)}
            <div class="line"><span class="what"><Icon name={b.icon} size={15} />{b.name}</span><span class="value">{b.detail}</span></div>
          {/each}
        </div>

        {#if o === 'link'}
          <p class="note">{todayHint}</p>
          {#if access.checkedEmpty}<p class="problem" role="alert"><Icon name="alert-circle" size={13} />Glaze still can’t read these files.</p>{/if}
        {:else if o === 'drag'}
          <p class="note">{nw ? 'Open System Settings, click Full Disk Access, then drag Glaze from the small window into the list.' : 'Open System Settings, then drag Glaze from the small window under it into the list.'}</p>
        {:else}
          <ol class="steps">
            {#each steps as t, i (t)}
              <li class:done={i === 0 && access.settingsOpen}><span class="num" aria-hidden="true">{i === 0 && access.settingsOpen ? '✓' : i + 1}</span>{t}</li>
            {/each}
          </ol>
          {#if nw && guided}
            <p class="why"><Icon name="info" size={13} /><span><strong>Why not Choose Folders?</strong> It lets Glaze read only the folders you pick. Mail, Photos and Messages would stay out of your backup, and the Backblaze app could read them all.</span></p>
          {/if}
          {#if !guided}
          <!-- Informational graphic: the row to look for, not a working control. -->
          <figure class="picture" aria-label="In System Settings, Full Disk Access: Glaze in the list with its switch on, and the + button under the list">
            <div class="crumb">Privacy & Security › Full Disk Access</div>
            <div class="fake">
              <span class="gl"><AppIcon size={18} />Glaze</span>
              <span class="sw" class:on={access.grant === 'full'}><span></span></span>
            </div>
            <div class="pm"><span class:hi={nw || !access.listed}>+</span><span>−</span></div>
          </figure>
          {/if}
          {#if guided}<p class="note">If System Settings offers to quit Glaze, choose Later. Glaze picks up the change by itself.</p>{/if}
        {/if}

        {#if waiting}
          <p class="busy" role="status"><span class="spin" aria-hidden="true"></span>Waiting for Full Disk Access… Glaze notices by itself.</p>
        {/if}
      {/if}
    </div>

    <footer>
      <div>
        {#if !full && !access.skipped}
          <button class="btn" onclick={() => access.skip()}>{partial ? (guided ? 'Continue Without Them' : 'Upload What Glaze Can Read') : 'Not Now'}</button>
        {/if}
      </div>
      <div class="row2">
        {#if full || access.skipped}
          <button class="btn primary" onclick={() => onclose?.()}>Continue</button>
        {:else}
          {#if o === 'link' && access.settingsOpen}<button class="btn" onclick={() => access.checkAgain()}>Check Again</button>{/if}
          <button class="btn primary" onclick={() => access.openSettings()}>Open System Settings</button>
        {/if}
      </div>
    </footer>
  </div>
</div>

<style>
  .win { position: relative; width: 500px; border-radius: var(--r-win); background: var(--bg-window); box-shadow: var(--shadow-window), 0 0 0 .5px var(--border); color: var(--text); font-size: 13px; }
  button { font: inherit; color: inherit; cursor: default; }
  .titlebar { position: relative; display: flex; align-items: center; gap: 8px; padding: 12px 14px 4px; }
  .titlebar .close, .titlebar .dot { width: 12px; height: 12px; padding: 0; border: 0; border-radius: 50%; background: var(--bg-selected); }
  .titlebar .close { background: #ff5f57; }
  .titlebar strong { position: absolute; left: 0; right: 0; text-align: center; font-size: 13px; pointer-events: none; }
  .page { padding: 16px 40px 26px; }
  header { display: flex; flex-direction: column; gap: 8px; }
  header > :global(.g-icon) { width: 44px; height: 48px; color: var(--accent); }
  header > :global(.g-icon.done) { color: var(--ok); }
  header > :global(.g-icon.warn) { color: var(--warn); }
  h2 { margin: 0; font-size: 22px; font-weight: 600; }
  header p { margin: 0; color: var(--text-2); }
  .content { margin-top: 18px; display: flex; flex-direction: column; gap: 8px; }
  .section { margin: 0; font-weight: 600; }
  .group { border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 1px var(--border); padding: 0 10px; }
  .line { display: flex; align-items: center; justify-content: space-between; min-height: 28px; }
  .line + .line { border-top: 1px solid var(--separator); }
  .what { display: flex; align-items: center; gap: 8px; }
  .what :global(.g-icon) { color: var(--text-2); }
  .value { color: var(--text-2); }
  .ok { display: flex; align-items: center; gap: 4px; color: var(--ok); }
  .note { margin: 4px 0 0; font-size: 12px; color: var(--text-2); }
  .problem { display: flex; gap: 5px; margin: 0; font-size: 12px; color: var(--error); }
  .busy { display: flex; align-items: center; gap: 8px; margin: 2px 0 0; color: var(--text-2); font-size: 12px; }
  .spin { width: 11px; height: 11px; border-radius: 50%; border: 2px solid var(--text-3); border-top-color: var(--text-2); animation: spin 1s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }

  .steps { list-style: none; margin: 6px 0 0; padding: 0; display: flex; flex-direction: column; gap: 5px; }
  .steps li { display: flex; align-items: flex-start; gap: 8px; }
  .num { flex: none; width: 16px; height: 16px; margin-top: 1px; border-radius: 50%; box-shadow: inset 0 0 0 1px var(--text-3); display: grid; place-items: center; font-size: 10px; color: var(--text-2); }
  .done .num { background: var(--ok); box-shadow: none; color: #fff; }
  .done { color: var(--text-2); }
  .why { display: flex; gap: 6px; margin: 2px 0 0; font-size: 12px; color: var(--text-2); }
  .why :global(.g-icon) { flex: none; margin-top: 2px; color: var(--accent); }
  .why strong { font-weight: 600; color: var(--text); }

  .picture { margin: 2px 0 0; padding: 8px 10px; border-radius: var(--r-md); background: var(--bg-group); display: flex; flex-direction: column; gap: 5px; }
  .crumb { font-size: 11px; color: var(--text-2); }
  .fake { display: flex; align-items: center; justify-content: space-between; padding: 5px 10px; border-radius: 8px 8px 0 0; background: var(--bg-content); box-shadow: 0 0 0 .5px var(--border); }
  .gl { display: flex; align-items: center; gap: 8px; }
  .sw { width: 30px; height: 17px; border-radius: 999px; background: rgba(120,120,128,.3); position: relative; }
  .sw span { position: absolute; top: 2px; left: 2px; width: 13px; height: 13px; border-radius: 50%; background: #fff; box-shadow: 0 1px 2px rgba(0,0,0,.3); }
  .sw.on { background: var(--accent); }
  .sw.on span { left: 15px; }
  .pm { display: flex; gap: 2px; margin-top: -5px; padding: 2px 6px; border-radius: 0 0 8px 8px; background: var(--bg-content); box-shadow: 0 0 0 .5px var(--border); font-size: 13px; }
  .pm span { width: 18px; text-align: center; border-radius: 4px; }
  .pm .hi { box-shadow: 0 0 0 2px var(--accent); color: var(--accent); font-weight: 700; }

  footer { display: flex; justify-content: space-between; align-items: center; padding-top: 22px; }
  .row2 { display: flex; gap: 10px; }
  .btn { padding: 6px 16px; border: 0; border-radius: 999px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); font-size: 13px; }
  .btn.primary { background: var(--accent); color: var(--accent-text); box-shadow: none; font-weight: 500; }
</style>
