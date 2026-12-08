<script lang="ts">
  /**
   * iOS companion: check on every computer and get files back from anywhere.
   * Backing up happens on the computers; the phone never pretends otherwise.
   */
  import { Badge, Button, Group, Icon, Row, Segmented, StatusMark, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { status } from '../../model/status';
  import { iosPrimary } from '../../model/platform';
  import type { Computer, FileNode } from '../../model/types';
  import * as f from '../../model/format';
  import SignIn from '../settings/SignIn.svelte';
  import { accountComputers, healthLabel, osIcon, toneFor } from './computers';

  let tab = $state<'computers' | 'browse' | 'settings'>('computers');
  let computer = $state<Computer | null>(null);
  let trail = $state<string[]>([]);
  let file = $state<FileNode | null>(null);
  let saved = $state(false);

  const computers = $derived(accountComputers());
  const primaryStatus = $derived(status(iosPrimary));

  function nodeAt(path: string[]): FileNode {
    let n = store.tree;
    for (const seg of path) n = n.children?.find((c) => c.name === seg) ?? n;
    return n;
  }
  const folder = $derived(nodeAt(trail));
  const title = $derived(
    tab === 'computers' ? (computer ? computer.name : 'Computers') : tab === 'browse' ? (file ? file.name : trail.at(-1) ?? 'Files') : 'Settings',
  );
  const canBack = $derived((tab === 'computers' && !!computer) || (tab === 'browse' && (trail.length > 0 || !!file)));

  function back() {
    if (tab === 'computers') computer = null;
    else if (file) file = null;
    else trail = trail.slice(0, -1);
    saved = false;
  }
  function openNode(n: FileNode) {
    if (n.kind === 'folder') trail = [...trail, n.name];
    else { file = n; saved = false; }
  }
  const icon = (n: FileNode) => n.kind === 'folder' ? 'folder' : /\.(heic|png)$/i.test(n.name) ? 'image' : /\.mov$/i.test(n.name) ? 'film' : /\.wav$/i.test(n.name) ? 'music' : 'file';
</script>

<div class="ios-app">
  {#if !store.signedIn}
    <div class="scroll signin"><SignIn /></div>
  {:else}
    <header class="nav" class:compact={canBack}>
      {#if canBack}<button class="back" onclick={back}><Icon name="chevron-left" size={22} />Back</button>{/if}
      <h1>{title}</h1>
    </header>

    <div class="scroll">
      {#if tab === 'computers' && !computer}
        <Group>
          {#each computers as c (c.id)}
            <Row title={c.name} subtitle="{healthLabel(c.health)} · {f.ago(c.lastBackup, store.now)}" icon={osIcon(c)} iconTone={toneFor(c.health)} chevron onclick={() => (computer = c)} />
          {/each}
        </Group>
        <p class="fine">{computers.length} computers · {f.bytes(computers.reduce((n, c) => n + c.bytes, 0))} protected</p>
      {:else if tab === 'computers' && computer}
        {@const live = computer.id === computers[0].id}
        <div class="hero tone-{toneFor(computer.health)}">
          {#if live}<StatusMark status={primaryStatus} size={72} />{:else}<StatusMark status={{ ...primaryStatus, tone: toneFor(computer.health), icon: computer.health === 'protected' ? 'check-circle' : 'alert-triangle', progress: null }} size={72} />{/if}
          <strong>{live ? primaryStatus.headline : healthLabel(computer.health)}</strong>
          <span>{live ? primaryStatus.detail : `Last backup ${f.ago(computer.lastBackup, store.now)}`}</span>
        </div>
        {#if computer.health === 'attention' && !live}
          <Group footer="Glaze on this computer hasn’t checked in. Open it there to resume backups.">
            <Row title="Not backed up for {f.ago(computer.lastBackup, store.now).replace(' ago', '')}" icon="alert-triangle" iconTone="warn" />
          </Group>
        {/if}
        {#if live && store.issuesOn(iosPrimary).length}
          <Group title="Needs attention on the Mac">
            {#each store.issuesOn(iosPrimary) as i (i.id)}<Row title={i.title} icon="alert-triangle" iconTone="warn" />{/each}
          </Group>
        {/if}
        {#if live}
          <Group footer="Encrypted iPhone backups include apps, messages and settings. Glaze on the Mac uploads each new one.">
            <Row title="iPhone backup on this Mac" subtitle="Made by Finder over Wi-Fi" icon="smartphone" iconTone="ok">{#snippet trailing()}3 days ago{/snippet}</Row>
          </Group>
        {/if}
        <Group>
          <Row title="Files" subtitle="{f.count(computer.files)} files" icon="folder" iconTone="busy" chevron onclick={() => { tab = 'browse'; trail = []; file = null; }} />
          <Row title="Size" icon="hard-drive">{#snippet trailing()}{f.bytes(computer!.bytes)}{/snippet}</Row>
          <Row title="Model" icon={osIcon(computer)}>{#snippet trailing()}{computer!.model}{/snippet}</Row>
        </Group>
      {:else if tab === 'browse' && !file}
        <div class="seg"><Segmented value={'mac'} options={[{ value: 'mac', label: computers[0].name }, { value: 'other', label: 'Other…' }]} /></div>
        <Group>
          {#each folder.children ?? [] as n (n.name)}
            <Row title={n.name} subtitle={n.kind === 'file' ? `${f.bytes(n.bytes ?? 0)} · ${f.ago(n.modified!, store.now)}` : `${n.children?.length} items`} icon={icon(n)} iconTone={n.kind === 'folder' ? 'busy' : undefined} chevron={n.kind === 'folder'} onclick={() => openNode(n)}>
              {#snippet trailing()}{#if n.deleted}<Badge tone="warn">Deleted</Badge>{/if}{/snippet}
            </Row>
          {/each}
        </Group>
      {:else if tab === 'browse' && file}
        <div class="preview"><Icon name={icon(file)} size={64} /><span>{f.bytes(file.bytes ?? 0)}</span></div>
        {#if saved}
          <p class="saved"><Icon name="check-circle" size={16} /> Saved to Files › Glaze</p>
        {:else}
          <div class="actions">
            <Button variant="primary" icon="download" full onclick={() => (saved = true)}>Save to Files</Button>
            <Button icon="external" full>Share…</Button>
          </div>
        {/if}
        <Group title="Versions">
          {#each file.versions ?? [] as v, i (v.id)}
            <Row title={i === 0 ? 'Latest' : f.dateTime(v.at)} subtitle={i === 0 ? f.dateTime(v.at) : f.bytes(v.bytes)} chevron onclick={() => (saved = false)} />
          {/each}
        </Group>
      {:else}
        <Group>
          <Row title={store.account.email} subtitle={store.account.plan} icon="user" iconTone="busy" />
        </Group>
        <Group title="This iPhone" footer={store.phone.enabled
          ? 'Uses one of your account’s computer licences. No app on iOS can read other apps, messages or settings. For those, turn on encrypted backups to your Mac, and Glaze backs those up too.'
          : 'Most people don’t need this. Glaze on your Mac already backs up iCloud Photos, iCloud Drive and the encrypted backups your iPhone makes to it.'}>
          <Row title="Back up this iPhone" subtitle="Experimental" icon="smartphone" iconTone="busy">
            {#snippet trailing()}<Toggle checked={store.phone.enabled} onchange={(v) => store.setPhoneBackup(v)} />{/snippet}
          </Row>
          {#if store.phone.enabled}
            <Row title="Photos and videos" subtitle="Originals, including ones only in iCloud" icon="image" iconTone="ok">
              {#snippet trailing()}<Toggle checked={store.phone.photos} onchange={(v) => (store.phone.photos = v)} />{/snippet}
            </Row>
            <Row title="Folders" subtitle={store.phone.folders.join(', ')} icon="folder" iconTone="busy" chevron onclick={() => {}} />
            <Row title="When" subtitle="Overnight, while charging on Wi-Fi · {f.count(store.phone.pending)} items waiting" icon="clock" />
          {/if}
        </Group>
        <Group title="Notifications" footer="The phone is the safety net: it notices when a computer goes quiet, even if that computer can’t tell you.">
          <Row title="Computer stops backing up" icon="bell" iconTone="error">{#snippet trailing()}<Toggle checked={store.settings.notifyStale} onchange={(v) => (store.settings.notifyStale = v)} />{/snippet}</Row>
          <Row title="Issues need attention" icon="alert-triangle" iconTone="warn">{#snippet trailing()}<Toggle checked={store.settings.notifyOnIssues} onchange={(v) => (store.settings.notifyOnIssues = v)} />{/snippet}</Row>
        </Group>
        <Group title="Security">
          <Row title="Require Face ID" icon="lock" iconTone="ok">{#snippet trailing()}<Toggle checked={true} />{/snippet}</Row>
          <Row title="Private encryption key" subtitle="Asked for before files are decrypted" icon="key">{#snippet trailing()}<Badge tone="ok">On</Badge>{/snippet}</Row>
        </Group>
        <Group><Row title="Sign out" onclick={() => store.signOut()} /></Group>
      {/if}
    </div>

    <nav class="tabbar">
      {#each [{ id: 'computers', label: 'Computers', icon: 'laptop' }, { id: 'browse', label: 'Files', icon: 'folder' }, { id: 'settings', label: 'Settings', icon: 'settings' }] as t (t.id)}
        <button class:active={tab === t.id} onclick={() => { tab = t.id as typeof tab; computer = null; file = null; }}>
          <Icon name={t.icon} size={24} />
          <span>{t.label}</span>
          {#if t.id === 'computers' && computers.some((c) => c.health === 'attention')}<i class="dot"></i>{/if}
        </button>
      {/each}
    </nav>
  {/if}
</div>

<style>
  .ios-app { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--bg-window); }
  .nav { padding: 58px 16px 8px; display: flex; flex-direction: column; gap: 2px; }
  h1 { margin: 0; font-size: 34px; font-weight: 700; letter-spacing: .01em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .compact h1 { font-size: 17px; font-weight: 600; text-align: center; margin-top: -26px; padding: 0 70px; }
  .back { align-self: flex-start; display: flex; align-items: center; gap: 0; border: 0; background: none; color: var(--accent); font-size: 17px; padding: 0; margin-left: -8px; height: 26px; }
  .scroll { flex: 1; overflow: auto; padding: 8px 16px 110px; display: flex; flex-direction: column; gap: 28px; }
  .signin { padding-top: 90px; }
  .fine { margin: -16px 16px 0; font-size: 13px; color: var(--text-2); }
  .hero { display: flex; flex-direction: column; align-items: center; gap: 6px; text-align: center; padding: 10px 0 0; }
  .hero strong { font-size: 22px; font-weight: 700; margin-top: 6px; }
  .hero span { color: var(--text-2); font-size: 15px; }
  .seg { margin-bottom: -12px; }
  .preview { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 30px; border-radius: 22px; background: var(--bg-group); color: var(--text-2); }
  .actions { display: flex; flex-direction: column; gap: 10px; }
  .saved { display: flex; gap: 6px; align-items: center; justify-content: center; color: var(--ok); margin: 0; }
  .tabbar {
    position: absolute; left: 16px; right: 16px; bottom: 26px; height: 64px; border-radius: 32px; display: flex; justify-content: space-around; align-items: center;
    background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: 0 6px 30px rgba(0,0,0,.14), inset 0 0 0 .5px var(--separator);
  }
  .tabbar button { position: relative; display: flex; flex-direction: column; align-items: center; gap: 2px; border: 0; background: none; color: var(--text); font-size: 10px; font-weight: 500; padding: 6px 18px; border-radius: 26px; }
  .tabbar button.active { color: var(--accent); background: var(--bg-selected); }
  .dot { position: absolute; top: 4px; right: 18px; width: 8px; height: 8px; border-radius: 50%; background: var(--error); }
</style>
