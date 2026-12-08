<script lang="ts">
  /**
   * iOS companion: check on every computer and get files back from anywhere.
   * Backing up happens on the computers; the phone never pretends otherwise.
   *
   * Each tab keeps its own state (navigation stack and scroll position) while
   * you visit another tab, like a UITabBarController. Files are pushed inside
   * the Computers tab. Restores are made on backblaze.com; this app lists the
   * prepared ones and saves them to Files.
   */
  import { Badge, Button, Group, Icon, ProgressBar, Row, StatusMark, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { status } from '../../model/status';
  import { iosPrimary } from '../../model/platform';
  import type { Computer, FileNode, PreparedRestore } from '../../model/types';
  import * as f from '../../model/format';
  import IosSignIn from './IosSignIn.svelte';
  import HealthGlyph from './HealthGlyph.svelte';
  import { accountComputers, healthLabel, osIcon, toneFor, updated } from './computers';

  type Tab = 'computers' | 'restores' | 'settings';
  let tab = $state<Tab>('computers');

  // Computers tab navigation stack: list → computer → files (trail) → file.
  let computer = $state<Computer | null>(null);
  let browsing = $state(false);
  let trail = $state<string[]>([]);
  let file = $state<FileNode | null>(null);

  // Modal presentation.
  let sheet = $state<'phone' | 'restore' | 'save' | null>(null);
  let restoreFor = $state<FileNode | null>(null);
  let saveId = $state<string | null>(null);
  let signOutAlert = $state(false);
  const destinations = ['On My iPhone › Glaze', 'iCloud Drive › Documents', 'Downloads'];
  let saveDest = $state(destinations[0]);
  let savedTo = $state<Record<string, string>>({});

  const computers = $derived(accountComputers());
  const attention = $derived(computers.filter((c) => c.health === 'attention').length);
  const primaryStatus = $derived(status(iosPrimary));
  const saving = $derived(store.restores.find((r) => r.id === saveId) ?? null);

  function nodeAt(path: string[]): FileNode {
    let n = store.tree;
    for (const seg of path) n = n.children?.find((c) => c.name === seg) ?? n;
    return n;
  }
  const folder = $derived(nodeAt(trail));

  const cTitle = $derived(file ? file.name : trail.length ? trail[trail.length - 1] : browsing ? 'Files' : computer ? computer.name : 'Computers');
  const cBack = $derived(
    file ? (trail.length ? trail[trail.length - 1] : 'Files')
    : trail.length ? (trail.length > 1 ? trail[trail.length - 2] : 'Files')
    : browsing ? computer?.name ?? 'Computers'
    : computer ? 'Computers' : null,
  );

  function cBackTap() {
    if (file) file = null;
    else if (trail.length) trail = trail.slice(0, -1);
    else if (browsing) browsing = false;
    else computer = null;
  }
  function popToRoot() { computer = null; browsing = false; trail = []; file = null; }
  function openNode(n: FileNode) {
    if (n.kind === 'folder') trail = [...trail, n.name];
    else file = n;
  }
  function selectTab(t: Tab) {
    if (t === tab && t === 'computers') popToRoot();
    tab = t;
  }
  const icon = (n: FileNode) => n.kind === 'folder' ? 'folder' : /\.(heic|png)$/i.test(n.name) ? 'image' : /\.mov$/i.test(n.name) ? 'film' : /\.wav$/i.test(n.name) ? 'music' : 'file';

  function askRestore(n: FileNode | null) { restoreFor = n; sheet = 'restore'; }
  function openWeb() {
    // Mock of handing off to backblaze.com; the job then shows up in "Your restores".
    store.requestRestore(restoreFor ? restoreFor.name : 'Restore (Dec 8)', restoreFor?.bytes ?? 312 * 1024 * 1024, restoreFor ? 1 : 214);
    sheet = null; tab = 'restores';
  }
  function askSave(r: PreparedRestore) { saveId = r.id; saveDest = destinations[0]; sheet = 'save'; }
  function confirmSave() {
    if (saveId) { savedTo[saveId] = saveDest; store.downloadRestore(saveId); }
    sheet = null;
  }
  function phoneToggle(on: boolean) {
    if (on) sheet = 'phone';
    else store.setPhoneBackup(false);
  }
  function confirmPhone() { store.setPhoneBackup(true); sheet = null; }

  const restoreSubtitle = (r: PreparedRestore) =>
    r.state === 'preparing' ? 'Preparing on backblaze.com · asked ' + f.ago(r.requested, store.now)
    : r.state === 'ready' ? `Ready · ${f.bytes(r.bytes)} · ${f.count(r.files)} files`
    : r.state === 'downloading' ? `Downloading · ${Math.round(r.progress)}%`
    : `Saved to ${savedTo[r.id] ?? 'Files'} · ${f.bytes(r.bytes)}`;
  const restoreIcon = (r: PreparedRestore) => ({ preparing: 'clock', ready: 'download', downloading: 'download', done: 'check-circle' })[r.state];
  const restoreTone = (r: PreparedRestore) => ({ preparing: 'muted', ready: 'busy', downloading: 'busy', done: 'ok' })[r.state];
</script>

{#snippet navbar(title: string, back: string | null, onback: () => void, large: boolean)}
  <header class="nav" class:compact={!large}>
    {#if back}<button class="back" onclick={onback}><Icon name="chevron-left" size={22} />{back}</button>{/if}
    <h1>{title}</h1>
  </header>
{/snippet}

<div class="ios-app">
  {#if !store.signedIn}
    <div class="scroll signin"><IosSignIn /></div>
  {:else}
    <!-- Computers -->
    <section class="panel" class:off={tab !== 'computers'} aria-hidden={tab !== 'computers'} inert={tab !== 'computers'}>
      {@render navbar(cTitle, cBack, cBackTap, !cBack)}
      {#if !cBack}
        <button class="refresh" aria-label="Refresh" onclick={() => store.refresh()}><Icon name="refresh" size={20} /></button>
      {/if}
      <div class="scroll">
        {#if !computer}
          <p class="updated">{updated()}</p>
          <Group>
            {#each computers as c (c.id)}
              <Row title={c.name} subtitle="{healthLabel(c.health)} · {f.ago(c.lastBackup, store.now)}" icon={osIcon(c)} iconTone={toneFor(c.health)} chevron onclick={() => (computer = c)}>
                {#snippet trailing()}<HealthGlyph health={c.health} />{/snippet}
              </Row>
            {/each}
          </Group>
          <p class="fine">{computers.length} computers · {f.bytes(computers.reduce((n, c) => n + c.bytes, 0))} protected. Glaze checks a few times a day, so this can be a little behind. Tap the refresh button to check now.</p>
        {:else if !browsing}
          {@const live = computer.id === computers[0].id}
          <div class="hero tone-{toneFor(computer.health)}">
            {#if live}<StatusMark status={primaryStatus} size={72} />{:else}<StatusMark status={{ ...primaryStatus, tone: toneFor(computer.health), icon: computer.health === 'protected' ? 'check-circle' : 'alert-triangle', progress: null }} size={72} />{/if}
            <strong>{live ? primaryStatus.headline : healthLabel(computer.health)}</strong>
            <span>{live ? primaryStatus.detail : `Last backup ${f.ago(computer.lastBackup, store.now)}`}</span>
            <span class="stamp">{updated()}</span>
          </div>
          {#if computer.health === 'attention' && !live}
            <Group footer="Glaze on this computer hasn’t checked in. Open it there to resume backups.">
              <Row title="Not backed up for {f.ago(computer.lastBackup, store.now).replace(' ago', '')}" icon="alert-triangle" iconTone="warn" />
            </Group>
          {/if}
          {#if live && store.issuesOn(iosPrimary).length}
            <Group title="Needs attention on {computer.name}">
              {#each store.issuesOn(iosPrimary) as i (i.id)}<Row title={i.title} icon="alert-triangle" iconTone="warn" />{/each}
            </Group>
          {/if}
          {#if live}
            <Group footer="Encrypted iPhone backups include apps, messages and settings. Glaze on the Mac uploads each new one.">
              <Row title="iPhone backup on this Mac" subtitle="Made by Finder over Wi-Fi" icon="smartphone" iconTone="ok">{#snippet trailing()}3 days ago{/snippet}</Row>
            </Group>
          {/if}
          <Group>
            <Row title="Files" subtitle="{f.count(computer.files)} files" icon="folder" iconTone="busy" chevron onclick={() => { browsing = true; trail = []; file = null; }} />
            <Row title="Size" icon="hard-drive">{#snippet trailing()}{f.bytes(computer!.bytes)}{/snippet}</Row>
            <Row title="Model" icon={osIcon(computer)}>{#snippet trailing()}{computer!.model}{/snippet}</Row>
          </Group>
        {:else if !file}
          <Group footer="Pick a file or folder to restore. Restores are made on backblaze.com.">
            {#each folder.children ?? [] as n (n.name)}
              <Row title={n.name} subtitle={n.kind === 'file' ? `${f.bytes(n.bytes ?? 0)} · ${f.ago(n.modified!, store.now)}` : `${n.children?.length} items`} icon={icon(n)} iconTone={n.kind === 'folder' ? 'busy' : undefined} chevron={n.kind === 'folder'} onclick={() => openNode(n)}>
                {#snippet trailing()}{#if n.deleted}<Badge tone="warn">Deleted</Badge>{/if}{/snippet}
              </Row>
            {/each}
          </Group>
        {:else}
          <div class="preview"><Icon name={icon(file)} size={64} /><span>{f.bytes(file.bytes ?? 0)}</span></div>
          <div class="actions">
            <Button variant="primary" icon="external" full onclick={() => askRestore(file)}>Restore on backblaze.com…</Button>
          </div>
          <Group title="Versions" footer="Pick the version on backblaze.com. The restored copy appears under Restores.">
            {#each file.versions ?? [] as v, i (v.id)}
              <Row title={i === 0 ? 'Latest' : f.dateTime(v.at)} subtitle={i === 0 ? f.dateTime(v.at) : f.bytes(v.bytes)} />
            {/each}
          </Group>
        {/if}
      </div>
    </section>

    <!-- Restores -->
    <section class="panel" class:off={tab !== 'restores'} aria-hidden={tab !== 'restores'} inert={tab !== 'restores'}>
      {@render navbar('Restores', null, () => {}, true)}
      <div class="scroll">
        <Group title="Your restores" footer={store.restores.length
          ? 'Restores are prepared on backblaze.com. When one is ready, save it to the Files app.'
          : 'Nothing yet. Restores are created on backblaze.com, then appear here to save to Files.'}>
          {#each store.restores as r (r.id)}
            <Row title={r.name} subtitle={restoreSubtitle(r)} icon={restoreIcon(r)} iconTone={restoreTone(r)}>
              {#if r.state === 'downloading'}<ProgressBar value={r.progress} />{/if}
              {#snippet trailing()}
                {#if r.state === 'ready'}<Button small onclick={() => askSave(r)}>Save to Files…</Button>
                {:else if r.state === 'done'}<Badge tone="ok">Saved</Badge>
                {:else if r.state === 'preparing'}<Badge tone="muted">Preparing</Badge>{/if}
              {/snippet}
            </Row>
          {/each}
        </Group>
        <Button variant="primary" icon="external" full onclick={() => askRestore(null)}>Request a Restore…</Button>
      </div>
    </section>

    <!-- Settings -->
    <section class="panel" class:off={tab !== 'settings'} aria-hidden={tab !== 'settings'} inert={tab !== 'settings'}>
      {@render navbar('Settings', null, () => {}, true)}
      <div class="scroll">
        <Group>
          <Row title={store.account.email} subtitle={store.account.plan} icon="user" iconTone="busy" />
        </Group>
        <Group title="This iPhone" footer={store.phone.enabled
          ? 'iOS can’t read other apps, messages or settings. For those, turn on encrypted backups to your Mac, and Glaze backs those up too.'
          : 'Most people don’t need this. Glaze on your Mac already backs up iCloud Photos, iCloud Drive and the encrypted backups your iPhone makes to it.'}>
          <Row title="Back up this iPhone" subtitle="Experimental" icon="smartphone" iconTone="busy">
            {#snippet trailing()}<Toggle label="Back up this iPhone" checked={store.phone.enabled} onchange={phoneToggle} />{/snippet}
          </Row>
          {#if store.phone.enabled}
            <Row title="Photos and videos" subtitle="Originals, including ones only in iCloud" icon="image" iconTone="ok">
              {#snippet trailing()}<Toggle label="Photos and videos" checked={store.phone.photos} onchange={(v) => (store.phone.photos = v)} />{/snippet}
            </Row>
            <Row title="Folders" subtitle={store.phone.folders.join(', ')} icon="folder" iconTone="busy" chevron onclick={() => {}} />
            <Row title={store.phone.running ? 'Backing up…' : store.phone.lastRun ? `Last backed up ${f.ago(store.phone.lastRun, store.now)}` : 'Not backed up yet'}
              subtitle={store.phone.running ? `${Math.round(store.phone.progress)}% · keeps going if you leave the app` : `Runs when charging on Wi-Fi · ${f.count(store.phone.pending)} items waiting`} icon="clock">
              {#if store.phone.running}<ProgressBar value={store.phone.progress} />{/if}
            </Row>
          {/if}
        </Group>
        {#if store.phone.enabled}
          <Button variant="secondary" icon="upload" full disabled={store.phone.running} onclick={() => store.backUpPhoneNow()}>Back Up Now</Button>
        {/if}
        <Group title="Notifications" footer="Glaze checks a few times a day, so alerts can arrive hours after something happens. It tells you if a computer hasn’t backed up in a while.">
          <Row title="Computer hasn’t backed up in a while" subtitle="Noticed at the next check" icon="bell" iconTone="error">{#snippet trailing()}<Toggle label="Computer hasn’t backed up in a while" checked={store.settings.notifyStale} onchange={(v) => (store.settings.notifyStale = v)} />{/snippet}</Row>
          <Row title="Issues need attention" subtitle="Noticed at the next check" icon="alert-triangle" iconTone="warn">{#snippet trailing()}<Toggle label="Issues need attention" checked={store.settings.notifyOnIssues} onchange={(v) => (store.settings.notifyOnIssues = v)} />{/snippet}</Row>
        </Group>
        <Group title="Security">
          <Row title="Require Face ID" icon="lock" iconTone="ok">{#snippet trailing()}<Toggle label="Require Face ID" checked={true} />{/snippet}</Row>
          <Row title="Private encryption key" subtitle="Asked for before files are decrypted" icon="key">{#snippet trailing()}<Badge tone="ok">On</Badge>{/snippet}</Row>
        </Group>
        <div class="danger"><Group><Row title="Sign Out" onclick={() => (signOutAlert = true)} /></Group></div>
      </div>
    </section>

    <nav class="tabbar" aria-label="Tabs">
      {#each [{ id: 'computers', label: 'Computers', icon: 'laptop' }, { id: 'restores', label: 'Restores', icon: 'history' }, { id: 'settings', label: 'Settings', icon: 'settings' }] as t (t.id)}
        <button class:active={tab === t.id} aria-current={tab === t.id} aria-label={t.id === 'computers' && attention ? `Computers, ${attention} need attention` : t.label} onclick={() => selectTab(t.id as Tab)}>
          <Icon name={t.icon} size={24} />
          <span>{t.label}</span>
          {#if t.id === 'computers' && attention}<i class="badge" aria-hidden="true">{attention}</i>{/if}
        </button>
      {/each}
    </nav>

    {#if sheet}
      <div class="scrim" role="presentation" onclick={() => (sheet = null)}></div>
      <div class="sheet" role="dialog" aria-modal="true">
        <span class="grab"></span>
        {#if sheet === 'phone'}
          <h2>Back Up This iPhone?</h2>
          <ul class="points">
            <li><Icon name="image" size={20} /><span><b>What’s backed up</b>Your photos and videos, including originals that only live in iCloud, and folders you pick in Files. Glaze asks for access to Photos.</span></li>
            <li><Icon name="alert-circle" size={20} /><span><b>What isn’t</b>Apps, messages and settings. iOS doesn’t allow it. Turn on encrypted backups to your Mac for those.</span></li>
            <li><Icon name="laptop" size={20} /><span><b>Counts as a computer</b>This iPhone uses one of your account’s computer licences.</span></li>
            <li><Icon name="battery" size={20} /><span><b>When it runs</b>When the phone is charging on Wi-Fi. iOS picks the exact time. Use Back Up Now to start one yourself.</span></li>
          </ul>
          <Button variant="primary" full onclick={confirmPhone}>Turn On Backup</Button>
          <Button variant="plain" full onclick={() => (sheet = null)}>Cancel</Button>
        {:else if sheet === 'restore'}
          <h2>Restore on backblaze.com</h2>
          <p class="lead">Restores are created on backblaze.com{restoreFor ? ` (we’ll start with “${restoreFor.name}”)` : ''}. Glaze opens the site in Safari. Choose what you want and Backblaze prepares it. It appears under Restores when it’s ready, usually within minutes, and you save it to Files from there.</p>
          <Button variant="primary" icon="external" full onclick={openWeb}>Open backblaze.com</Button>
          <Button variant="plain" full onclick={() => (sheet = null)}>Cancel</Button>
        {:else if sheet === 'save' && saving}
          <h2>Save to Files</h2>
          <p class="lead">{saving.name} · {f.bytes(saving.bytes)}{saving.encrypted ? ' · unlocked here with your private key' : ''}</p>
          <Group>
            {#each destinations as d (d)}
              <Row title={d} icon={d === 'Downloads' ? 'download' : d.startsWith('iCloud') ? 'cloud' : 'smartphone'} iconTone="busy" selected={saveDest === d} onclick={() => (saveDest = d)}>
                {#snippet trailing()}{#if saveDest === d}<Icon name="check" size={18} />{/if}{/snippet}
              </Row>
            {/each}
          </Group>
          <Button variant="primary" icon="download" full onclick={confirmSave}>Save</Button>
          <Button variant="plain" full onclick={() => (sheet = null)}>Cancel</Button>
        {/if}
      </div>
    {/if}

    {#if signOutAlert}
      <div class="scrim dim" role="presentation"></div>
      <div class="alert" role="alertdialog" aria-modal="true" aria-labelledby="so-t">
        <div class="abody"><strong id="so-t">Sign Out?</strong><span>Backups on your computers aren’t affected. You’ll need to sign in again to see them.</span></div>
        <div class="abtns">
          <button onclick={() => (signOutAlert = false)}>Cancel</button>
          <button class="destructive" onclick={() => { signOutAlert = false; store.signOut(); popToRoot(); tab = 'computers'; }}>Sign Out</button>
        </div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .ios-app { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--bg-window); overflow: hidden; }
  .panel { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--bg-window); }
  .panel.off { visibility: hidden; pointer-events: none; }
  .nav { position: relative; padding: 58px 16px 8px; display: flex; flex-direction: column; gap: 2px; }
  h1 { margin: 0; font-size: 34px; font-weight: 700; letter-spacing: .01em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .compact h1 { font-size: 17px; font-weight: 600; text-align: center; margin-top: -26px; padding: 0 90px; }
  .back { align-self: flex-start; display: flex; align-items: center; gap: 0; border: 0; background: none; color: var(--accent); font-size: 17px; padding: 0; margin-left: -8px; height: 26px; max-width: 120px; overflow: hidden; white-space: nowrap; z-index: 1; }
  .refresh { position: absolute; right: 16px; top: 60px; z-index: 2; width: 34px; height: 34px; border-radius: 50%; border: 0; background: var(--accent-soft); color: var(--accent); display: grid; place-items: center; }
  .scroll { flex: 1; overflow: auto; padding: 8px 16px 110px; display: flex; flex-direction: column; gap: 28px; }
  .signin { padding-top: 90px; }
  .updated { margin: -4px 16px -16px; font-size: 13px; color: var(--text-2); }
  .fine { margin: -16px 16px 0; font-size: 13px; color: var(--text-2); }
  .fine :global(.g-icon) { vertical-align: -2px; }
  .hero { display: flex; flex-direction: column; align-items: center; gap: 6px; text-align: center; padding: 10px 0 0; }
  .hero strong { font-size: 22px; font-weight: 700; margin-top: 6px; }
  .hero span { color: var(--text-2); font-size: 15px; }
  .hero .stamp { font-size: 13px; }
  .preview { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 30px; border-radius: 22px; background: var(--bg-group); color: var(--text-2); }
  .actions { display: flex; flex-direction: column; gap: 10px; }
  .danger :global(.g-row) { justify-content: center; }
  .danger :global(.text) { flex: none; }
  .danger :global(.title) { color: var(--error); }
  .tabbar {
    position: absolute; left: 16px; right: 16px; bottom: 26px; height: 64px; border-radius: 32px; display: flex; justify-content: space-around; align-items: center; z-index: 3;
    background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: 0 6px 30px rgba(0,0,0,.14), inset 0 0 0 .5px var(--separator);
  }
  .tabbar button { position: relative; display: flex; flex-direction: column; align-items: center; gap: 2px; border: 0; background: none; color: var(--text); font-size: 10px; font-weight: 500; padding: 6px 18px; border-radius: 26px; }
  .tabbar button.active { color: var(--accent); background: var(--bg-selected); }
  .badge { position: absolute; top: 2px; right: 10px; min-width: 18px; height: 18px; padding: 0 5px; box-sizing: border-box; border-radius: 9px; background: var(--error); color: #fff; font-size: 12px; font-weight: 600; font-style: normal; line-height: 18px; text-align: center; }

  .scrim { position: absolute; inset: 0; background: rgba(0,0,0,.35); z-index: 10; }
  .scrim.dim { background: rgba(0,0,0,.4); z-index: 20; }
  .sheet {
    position: absolute; left: 8px; right: 8px; bottom: 8px; z-index: 11; max-height: 88%; overflow: auto; border-radius: 38px;
    background: var(--bg-window); padding: 10px 20px 28px; display: flex; flex-direction: column; gap: 12px; box-shadow: 0 -4px 40px rgba(0,0,0,.25);
  }
  .grab { align-self: center; width: 36px; height: 5px; border-radius: 3px; background: var(--text-3); }
  .sheet h2 { margin: 6px 0 0; font-size: 22px; font-weight: 700; text-align: center; }
  .lead { margin: 0; font-size: 15px; color: var(--text-2); text-align: center; }
  .points { list-style: none; margin: 4px 0; padding: 0; display: flex; flex-direction: column; gap: 14px; }
  .points li { display: flex; gap: 14px; align-items: flex-start; font-size: 15px; color: var(--text-2); }
  .points li :global(.g-icon) { color: var(--accent); margin-top: 2px; flex: none; }
  .points b { display: block; color: var(--text); font-weight: 600; }
  .alert { position: absolute; z-index: 21; left: 50%; top: 50%; transform: translate(-50%, -50%); width: 270px; border-radius: 14px; overflow: hidden; background: var(--popover-bg); backdrop-filter: var(--blur); text-align: center; box-shadow: 0 10px 40px rgba(0,0,0,.3); }
  .abody { padding: 18px 16px; display: flex; flex-direction: column; gap: 4px; }
  .abody strong { font-size: 17px; font-weight: 600; }
  .abody span { font-size: 13px; }
  .abtns { display: flex; box-shadow: inset 0 .5px 0 var(--separator); }
  .abtns button { flex: 1; border: 0; background: none; padding: 12px; font-size: 17px; color: var(--accent); }
  .abtns button + button { box-shadow: inset .5px 0 0 var(--separator); font-weight: 600; }
  .abtns .destructive { color: var(--error); }
</style>
