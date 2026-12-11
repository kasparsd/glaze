<script lang="ts">
  /**
   * iOS companion: check on every computer and get files back from anywhere.
   * Backing up happens on the computers; the phone never pretends otherwise.
   */
  import { Badge, Button, Group, Icon, Row, Select, StatusMark, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { status } from '../../model/status';
  import { iosPrimary } from '../../model/platform';
  import type { Computer, FileNode } from '../../model/types';
  import * as f from '../../model/format';
  import SetupFlow from '../SetupFlow.svelte';
  import { symbols } from '../../model/contract';
  import { accountComputers, healthLabel, isAttention, osIcon, toneFor } from './computers';

  let tab = $state<'computers' | 'browse' | 'settings'>('computers');
  let computer = $state<Computer | null>(null);
  let trail = $state<string[]>([]);
  let file = $state<FileNode | null>(null);
  let saved = $state(false);
  /** Whose files the Files tab shows, and which version of the open file is picked. */
  let browsing = $state<string | null>(null);
  let version = $state(0);
  let signingOut = $state(false);

  const computers = $derived(accountComputers());
  const browsed = $derived(computers.find((c) => c.id === browsing) ?? computers[0]);
  const items = (n: number) => `${n} ${n === 1 ? 'item' : 'items'}`;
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
    else { file = n; saved = false; version = 0; }
  }
  const icon = (n: FileNode) => n.kind === 'folder' ? 'folder' : /\.(heic|png)$/i.test(n.name) ? 'image' : /\.mov$/i.test(n.name) ? 'film' : /\.wav$/i.test(n.name) ? 'music' : 'file';
</script>

<div class="ios-app">
  {#if !store.signedIn}
    <div class="scroll signin"><SetupFlow viewer /></div>
  {:else}
    <header class="nav" class:compact={canBack}>
      {#if canBack}<button class="back" aria-label="Back" onclick={back}><Icon name="chevron-left" size={22} /></button>{/if}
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
          {#if live}<StatusMark status={primaryStatus} size={72} />{:else}<StatusMark status={{ ...primaryStatus, tone: toneFor(computer.health), icon: symbols[computer.health], progress: null }} size={72} />{/if}
          <strong>{live ? primaryStatus.headline : healthLabel(computer.health)}</strong>
          <span>{live ? primaryStatus.detail : `Last backup ${f.ago(computer.lastBackup, store.now)}`}</span>
        </div>
        {#if isAttention(computer.health) && !live}
          <Group footer="Glaze on this computer hasn’t checked in. Open it there to resume backups.">
            <Row title="Not backed up for {f.ago(computer.lastBackup, store.now).replace(' ago', '')}" icon="alert-triangle" iconTone="warn" />
          </Group>
        {/if}
        {#if live && store.issuesOn(iosPrimary).length}
          <Group title="Needs attention on the Mac">
            {#each store.issuesOn(iosPrimary) as i (i.id)}<Row title={i.title} icon="alert-triangle" iconTone="warn" />{/each}
          </Group>
        {/if}
        <Group>
          <Row title="Files" subtitle="{f.count(computer.files)} files" icon="folder" iconTone="busy" chevron onclick={() => { browsing = computer!.id; tab = 'browse'; trail = []; file = null; }} />
          <Row title="Size" icon="hard-drive">{#snippet trailing()}{f.bytes(computer!.bytes)}{/snippet}</Row>
          <Row title="Model" icon={osIcon(computer)}>{#snippet trailing()}{computer!.model}{/snippet}</Row>
        </Group>
      {:else if tab === 'browse' && !file}
        <Group>
          <Row title="Computer">
            {#snippet trailing()}<Select value={browsed.id} onchange={(v) => { browsing = v; trail = []; }} options={computers.map((c) => ({ value: c.id, label: c.name }))} />{/snippet}
          </Row>
        </Group>
        <Group>
          {#each folder.children ?? [] as n (n.name)}
            <Row title={n.name} subtitle={n.kind === 'file' ? `${f.bytes(n.bytes ?? 0)} · ${f.ago(n.modified!, store.now)}` : items(n.children?.length ?? 0)} icon={icon(n)} iconTone={n.kind === 'folder' ? 'busy' : undefined} chevron={n.kind === 'folder'} onclick={() => openNode(n)}>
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
            <Row title={i === 0 ? 'Latest' : f.dateTime(v.at)} subtitle={i === 0 ? f.dateTime(v.at) : f.bytes(v.bytes)} onclick={() => { version = i; saved = false; }}>
              {#snippet trailing()}{#if version === i}<span class="check" aria-label="Selected"><Icon name="check" size={18} /></span>{/if}{/snippet}
            </Row>
          {/each}
        </Group>
      {:else}
        <Group>
          <Row title={store.account.email} subtitle={store.account.plan} icon="user" iconTone="busy" />
        </Group>
        <Group title="Notifications" footer="The phone is the safety net: it notices when a computer goes quiet, even if that computer can’t tell you.">
          <Row title="Computer stops backing up" icon="bell" iconTone="error">{#snippet trailing()}<Toggle checked={store.settings.notifyStale} onchange={(v) => (store.settings.notifyStale = v)} />{/snippet}</Row>
          <Row title="Issues need attention" icon="alert-triangle" iconTone="warn">{#snippet trailing()}<Toggle checked={store.settings.notifyOnIssues} onchange={(v) => (store.settings.notifyOnIssues = v)} />{/snippet}</Row>
        </Group>
        <Group title="Security">
          <Row title="Private encryption key" subtitle="Asked for before files are decrypted" icon="key">{#snippet trailing()}<Badge tone="ok">On</Badge>{/snippet}</Row>
        </Group>
        {#if signingOut}
          <Group footer="You’ll need your password to see your computers again.">
            <Row title="Sign out of Glaze" onclick={() => { signingOut = false; store.signOut(); }} />
            <Row title="Cancel" onclick={() => (signingOut = false)} />
          </Group>
        {:else}
          <Group><Row title="Sign out" onclick={() => (signingOut = true)} /></Group>
        {/if}
      {/if}
    </div>

    <nav class="tabbar">
      {#each [{ id: 'computers', label: 'Computers', icon: 'laptop' }, { id: 'browse', label: 'Files', icon: 'folder' }, { id: 'settings', label: 'Settings', icon: 'settings' }] as t (t.id)}
        <button class:active={tab === t.id} onclick={() => { tab = t.id as typeof tab; computer = null; file = null; }}>
          <Icon name={t.icon} size={24} />
          <span>{t.label}</span>
          {#if t.id === 'computers' && computers.some((c) => isAttention(c.health))}<i class="dot"></i>{/if}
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
  .check { color: var(--accent); display: flex; }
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
