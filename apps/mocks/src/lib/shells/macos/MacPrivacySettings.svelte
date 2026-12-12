<script lang="ts">
  /**
   * Stand-in for System Settings › Privacy & Security, for the Full Disk Access lab only. It is the
   * OS’s window, not Glaze’s: drawn so the flow can be tried end to end. Neutral icons, no Apple
   * artwork. Two flows (see access.svelte.ts): before macOS 27.3, and 27.3 with its Choose Folders /
   * Bypass System Protections sheet. The 27.3 wording here is approximate: it is taken from Apple’s
   * support article and reports of the release candidate, not from screenshots.
   */
  import { AppIcon, Icon, Toggle } from '../../ui';
  import { access, bypassKinds, chosenFolders, otherApps } from '../../model/access.svelte';

  let { onclose }: { onclose?: () => void } = $props();

  const panes = [
    ['wifi', 'Wi-Fi'], ['sliders', 'Network'], ['battery', 'Battery'], ['settings', 'General'],
    ['monitor', 'Displays'], ['search', 'Spotlight'], ['bell', 'Notifications'], ['shield', 'Privacy & Security'],
    ['lock', 'Touch ID & Password'], ['user', 'Users & Groups'],
  ] as const;
  const privacyRows = ['Location Services', 'Contacts', 'Calendars', 'Photos', 'Files & Folders', 'Full Disk Access', 'Accessibility', 'Screen & System Audio Recording'];

  const glazeRow = $derived(access.newFlow ? access.grant === 'full' : access.listed);
  const accepts = (e: DragEvent) => e.dataTransfer?.types.includes('application/x-glaze-app');
  function over(e: DragEvent) {
    if (!accepts(e)) return;
    e.preventDefault();
    e.dataTransfer!.dropEffect = access.dropWorks ? 'copy' : 'none';
    access.dropping = access.dropWorks;
  }
  function drop(e: DragEvent) { if (!accepts(e)) return; e.preventDefault(); access.dropped(); }
  let folders = $state<string[]>([...chosenFolders]);
</script>

<div class="win" role="dialog" aria-label="System Settings">
  <aside>
    <div class="lights"><button class="r" aria-label="Close System Settings" onclick={() => onclose?.()}></button><span></span><span></span></div>
    <div class="search"><Icon name="search" size={12} /><span>Search</span></div>
    <nav>
      {#each panes as [icon, name] (name)}
        <span class="pane" class:on={name === 'Privacy & Security'}><span class="tile"><Icon name={icon} size={12} /></span>{name}</span>
      {/each}
    </nav>
  </aside>
  <main>
    <header>
      <span class="nav">
        <button aria-label="Back" disabled={access.page === 'privacy'} onclick={() => (access.page = 'privacy')}><Icon name="chevron-left" size={14} /></button>
        <Icon name="chevron-right" size={14} />
      </span>
      <strong>{access.page === 'privacy' ? 'Privacy & Security' : 'Full Disk Access'}</strong>
    </header>
    <div class="body">
      {#if access.page === 'privacy'}
        <div class="group rows">
          {#each privacyRows as r (r)}
            {#if r === 'Full Disk Access'}
              <button class="row link" onclick={() => (access.page = 'fda')}><span class="tile blue"><Icon name="folder" size={12} /></span><span class="name">{r}</span><Icon name="chevron-right" size={13} /></button>
            {:else}
              <span class="row"><span class="tile"><Icon name={r === 'Files & Folders' ? 'folder' : r === 'Photos' ? 'image' : r === 'Calendars' ? 'calendar' : r === 'Contacts' ? 'user' : 'shield'} size={12} /></span><span class="name">{r}</span>
                {#if r === 'Files & Folders' && access.grant === 'folders'}<small class="badge">Glaze</small>{/if}
                <Icon name="chevron-right" size={13} /></span>
            {/if}
          {/each}
        </div>
      {:else}
        <div class="group intro">
          <span class="tile big"><Icon name="folder" size={18} /></span>
          <div>
            <strong>Full Disk Access</strong>
            <p>Allow the applications below to access data like Mail, Messages, Safari, Home, Time Machine backups and certain administrative settings for all users on this Mac.</p>
          </div>
        </div>

        <div class="group list" class:dropping={access.dropping} class:refused={access.refused} role="list" aria-label="Applications with Full Disk Access"
          ondragover={over} ondragleave={() => (access.dropping = false)} ondrop={drop}>
          {#each otherApps as a (a.name)}
            <div class="row" role="listitem">
              <span class="appicon" style:--h={a.hue} aria-hidden="true">{a.name[0]}</span>
              <span class="name">{a.name}</span>
              <Toggle checked={a.on} label={a.name} />
            </div>
          {/each}
          {#if glazeRow}
            <div class="row glaze" role="listitem">
              <AppIcon size={22} />
              <span class="name">Glaze</span>
              <Toggle checked={access.grant === 'full'} label="Glaze" onchange={(v) => access.toggle(v)} />
            </div>
          {/if}
          <div class="pm">
            <button aria-label="Add an application" onclick={() => (access.sheet = 'chooser')}>+</button>
            <button aria-label="Remove the selected application" disabled>−</button>
          </div>
        </div>
        {#if access.refused}<p class="refusal" role="status">The list doesn’t accept dropped apps on macOS 27.3. Use +.</p>{/if}
      {/if}
    </div>
  </main>

  {#if access.sheet && access.sheet !== 'relaunch'}
    <div class="sheet-host">
      {#if access.sheet === 'chooser'}
        <div class="sheet chooser" role="dialog" aria-label="Choose an application">
          {#if access.newFlow}
            <div class="path">Apps asking for access</div>
            <ul><li><button class="pick" onclick={() => access.choose()}><AppIcon size={16} />Glaze</button></li></ul>
          {:else}
            <div class="path"><Icon name="folder" size={13} /> Applications</div>
            <ul>
              {#each ['Backblaze', 'Calendar', 'Glaze', 'Mail', 'Notes', 'Photos', 'Safari'] as n (n)}
                <li>
                  <button class:pick={n === 'Glaze'} onclick={() => n === 'Glaze' && access.choose()}>
                    {#if n === 'Glaze'}<AppIcon size={16} />{:else}<span class="appicon small" aria-hidden="true">{n[0]}</span>{/if}{n}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
          <footer><button onclick={() => access.cancelSheet()}>Cancel</button><button class="primary" onclick={() => access.choose()}>{access.newFlow ? 'Add' : 'Open'}</button></footer>
        </div>
      {:else if access.sheet === 'scope'}
        <div class="sheet alert" role="alertdialog" aria-label="Allow Glaze to access protected data?">
          <AppIcon size={44} />
          <strong>Allow “Glaze” to access protected data?</strong>
          <p>Choose the folders and apps it can use, or bypass system protections to give it access to everything.</p>
          <button class="primary" onclick={() => access.chooseFolders()}>Choose Folders…</button>
          <button onclick={() => access.bypass()}>Bypass System Protections…</button>
          <button onclick={() => access.cancelSheet()}>Cancel</button>
        </div>
      {:else if access.sheet === 'folders'}
        <div class="sheet chooser" role="dialog" aria-label="Choose folders">
          <div class="path">Folders “Glaze” can use</div>
          <ul>
            {#each [...chosenFolders, 'Pictures'] as f (f)}
              <li><label class="chk"><input type="checkbox" value={f} bind:group={folders} />{f}</label></li>
            {/each}
          </ul>
          <footer><button onclick={() => access.cancelSheet()}>Cancel</button><button class="primary" onclick={() => access.confirmFolders()}>Allow</button></footer>
        </div>
      {:else if access.sheet === 'bypass'}
        <div class="sheet chooser" role="dialog" aria-label="Bypass System Protections">
          <div class="path"><Icon name="alert-triangle" size={13} /> “Glaze” will be able to read:</div>
          <ul class="kinds">
            {#each bypassKinds as k, i (k)}
              <li><span>{k}</span>{#if i < access.bypassOk}<span class="ok"><Icon name="check" size={12} /></span>{:else if i === access.bypassOk}<button onclick={() => access.okKind()}>OK</button>{:else}<span class="later">OK</span>{/if}</li>
            {/each}
          </ul>
          <footer><button onclick={() => access.cancelSheet()}>Cancel</button><button class="primary" disabled={access.bypassOk < bypassKinds.length} onclick={() => access.confirmBypass()}>Turn On Full Disk Access</button></footer>
        </div>
      {:else if access.sheet === 'password'}
        <div class="sheet alert" role="alertdialog" aria-label="Authenticate">
          <span class="fp" aria-hidden="true"><Icon name="lock" size={26} /></span>
          <strong>Privacy & Security</strong>
          <p>Touch ID or enter your password to allow this.</p>
          <button class="primary" onclick={() => access.authenticate()}>Touch ID</button>
          <button onclick={() => access.authenticate()}>Use Password…</button>
          <button onclick={() => access.cancelSheet()}>Cancel</button>
        </div>
      {/if}
    </div>
  {/if}

  {#if access.sheet === 'relaunch'}
    <div class="sheet-host">
      <div class="sheet alert" role="alertdialog" aria-label="Quit Glaze?">
        <AppIcon size={44} />
        <strong>“Glaze” may not be able to use this access until it is quit.</strong>
        <p>{access.newFlow ? 'Quit “Glaze” now and open it again yourself, or do it later.' : 'You can choose to quit “Glaze” now, or do it on your own later.'}</p>
        <button class="primary" onclick={() => access.answerRelaunch(true)}>{access.newFlow ? 'Quit Now' : 'Quit & Reopen'}</button>
        <button onclick={() => access.answerRelaunch(false)}>Later</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .win { position: relative; width: 700px; height: 540px; display: flex; border-radius: var(--r-win); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); color: var(--text); font-size: 13px; }
  button { font: inherit; color: inherit; cursor: default; }
  aside { width: 210px; flex: none; display: flex; flex-direction: column; background: var(--bg-sidebar); border-right: .5px solid var(--separator); }
  .lights { display: flex; gap: 8px; padding: 16px 16px 12px; }
  .lights button, .lights span { width: 12px; height: 12px; border-radius: 50%; border: 0; padding: 0; background: var(--text-3); opacity: .5; }
  .lights .r { background: #ff5f57; opacity: 1; }
  .search { display: flex; align-items: center; gap: 6px; margin: 0 12px 10px; padding: 4px 8px; border-radius: 999px; background: var(--bg-selected); color: var(--text-2); font-size: 12px; }
  nav { display: flex; flex-direction: column; gap: 1px; padding: 0 10px; }
  .pane { display: flex; align-items: center; gap: 8px; padding: 4px 6px; border-radius: 6px; }
  .pane.on { background: var(--accent); color: #fff; }
  .tile { width: 20px; height: 20px; flex: none; display: grid; place-items: center; border-radius: 5px; background: #8e8e93; color: #fff; }
  .tile.blue { background: #3d8ef7; }
  .tile.big { width: 36px; height: 36px; border-radius: 9px; background: #3d8ef7; }
  .pane.on .tile { background: rgba(255,255,255,.25); }
  main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  header { flex: none; height: 52px; display: flex; align-items: center; gap: 12px; padding: 0 18px; }
  .nav { display: flex; align-items: center; gap: 6px; color: var(--text-2); }
  .nav button { display: grid; border: 0; background: none; padding: 0; color: var(--text); }
  .nav button:disabled { color: var(--text-3); }
  header strong { font-size: 15px; }
  .body { flex: 1; overflow: auto; padding: 4px 22px 22px; display: flex; flex-direction: column; gap: 14px; }
  .group { border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--border); }
  .intro { display: flex; gap: 12px; padding: 12px; }
  .intro p { margin: 4px 0 0; font-size: 12px; color: var(--text-2); }
  .rows, .list { padding: 2px 12px 0; }
  .rows { padding-bottom: 2px; }
  .list { transition: box-shadow .15s; }
  .list.dropping { box-shadow: inset 0 0 0 2px var(--accent); background: var(--accent-soft); }
  .list.refused { animation: shake .3s; }
  @keyframes shake { 25% { translate: -4px 0; } 75% { translate: 4px 0; } }
  .refusal { margin: -6px 0 0; font-size: 12px; color: var(--text-2); }
  .row { display: flex; align-items: center; gap: 10px; min-height: 36px; width: 100%; }
  .row + .row { border-top: .5px solid var(--separator); }
  .row.link { border: 0; border-top: .5px solid var(--separator); background: none; padding: 0; text-align: left; }
  .row.link:hover { background: var(--bg-hover); }
  .row :global(.g-icon) { color: var(--text-3); }
  .row .tile :global(.g-icon) { color: #fff; }
  .badge { font-size: 11px; color: var(--text-2); }
  .name { flex: 1; }
  .appicon { width: 22px; height: 22px; flex: none; display: grid; place-items: center; border-radius: 6px; font-size: 11px; font-weight: 700; color: #fff; background: hsl(var(--h, 0) 10% 48%); }
  .appicon.small { width: 16px; height: 16px; font-size: 9px; border-radius: 4px; }
  .row.glaze { animation: arrive .35s ease-out; }
  @keyframes arrive { from { opacity: 0; transform: translateY(-4px); } }
  @media (prefers-reduced-motion: reduce) { .row.glaze, .list.refused { animation: none; } .list { transition: none; } }
  .pm { display: flex; border-top: .5px solid var(--separator); margin: 0 -12px; padding: 4px 8px; }
  .pm button { width: 26px; height: 22px; border: 0; background: none; font-size: 15px; }
  .pm button:disabled { color: var(--text-3); }

  .sheet-host { position: absolute; inset: 0; display: grid; place-items: start center; padding-top: 52px; background: rgba(0,0,0,.08); z-index: 4; }
  .sheet { background: var(--bg-window); border-radius: 18px; box-shadow: var(--shadow-window); }
  .alert { width: 270px; padding: 20px; display: flex; flex-direction: column; align-items: center; gap: 8px; text-align: center; }
  .alert p { margin: 0 0 6px; font-size: 12px; color: var(--text-2); }
  .alert button { align-self: stretch; padding: 5px 0; border: 0; border-radius: 999px; background: var(--bg-selected); }
  .primary { background: var(--accent) !important; color: #fff !important; }
  .primary:disabled { opacity: .4; }
  .fp { width: 52px; height: 52px; display: grid; place-items: center; border-radius: 50%; background: var(--accent-soft); color: var(--error); }
  .chooser { width: 360px; padding: 12px; }
  .path { display: flex; align-items: center; gap: 6px; padding: 2px 6px 8px; font-weight: 600; color: var(--text-2); }
  .chooser ul { list-style: none; margin: 0; padding: 4px; border-radius: 8px; background: var(--bg-content); box-shadow: inset 0 0 0 .5px var(--border); }
  .chooser li button { display: flex; align-items: center; gap: 8px; width: 100%; padding: 3px 6px; border: 0; border-radius: 5px; background: none; text-align: left; }
  .chooser li button.pick:hover, .chooser li button.pick:focus { background: var(--accent); color: #fff; }
  .chk { display: flex; align-items: center; gap: 8px; padding: 3px 6px; }
  .kinds li { display: flex; justify-content: space-between; align-items: center; padding: 4px 6px; }
  .kinds li + li { border-top: .5px solid var(--separator); }
  .kinds button { width: auto !important; padding: 1px 12px !important; border-radius: 999px !important; background: var(--bg-selected) !important; }
  .kinds .ok { color: var(--ok); display: grid; }
  .kinds .later { color: var(--text-3); padding: 0 12px; }
  .chooser footer { display: flex; justify-content: flex-end; gap: 8px; padding-top: 10px; }
  .chooser footer button { padding: 4px 16px; border: 0; border-radius: 999px; background: var(--bg-selected); }
</style>
