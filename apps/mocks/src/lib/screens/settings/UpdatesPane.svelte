<script lang="ts">
  /**
   * Mirrors UpdatesPage in apps/glaze-macos/Sources/GlazeUI/UpdatesView.swift: the one place for
   * updates, in a fixed order. News first, only when there is some: an update on offer (its notes
   * as formatted text, then the choice), its download, or what changed right after an update.
   * Then this Mac's version with Release Notes… and Check Now, then the automatic-update choices
   * (docs/approach/app-updates.md).
   */
  import { Button, Group, Row, Toggle } from '../../ui';
  import PaneHeader from './PaneHeader.svelte';

  type Phase = 'idle' | 'checking' | 'available' | 'downloading' | 'ready' | 'updated';
  let phase = $state<Phase>('available');
  let auto = $state(true);
  let download = $state(false);
  let showsAll = $state(false);

  type Block = { kind: 'p' | 'li' | 'h'; text: string; label?: string };
  const offer: { version: string; notes: Block[] } = {
    version: '0.2.0',
    notes: [
      { kind: 'p', text: 'Glaze now updates itself, and shows you what changed before you install.' },
      { kind: 'li', text: 'Backups switch to the new version on their own, after finishing what they’re doing.' },
      { kind: 'li', label: 'Fixed:', text: 'the menu no longer shows an old upload time after waking from sleep.' },
    ],
  };
  const older: Block[] = [
    { kind: 'p', text: 'The first test release of Glaze for Mac.' },
    { kind: 'li', text: 'Take over from the Backblaze app.' },
    { kind: 'li', text: 'Restore Files… browses everything Glaze uploaded.' },
  ];

  const version = $derived(phase === 'updated' ? '0.2.0 (420)' : '0.1.0 (412)');
  const hasOffer = $derived(phase === 'available' || phase === 'downloading' || phase === 'ready');
  const status = $derived(phase === 'checking' ? 'Checking for updates…' : 'Last checked 3 hours ago');

  function check() {
    phase = 'checking';
    setTimeout(() => (phase = 'available'), 900);
  }
  function install() {
    phase = 'downloading';
    setTimeout(() => (phase = 'ready'), 1200);
  }
</script>

{#snippet notes(blocks: Block[])}
  <div class="notes">
    {#each blocks as b}
      {#if b.kind === 'p'}<p>{b.text}</p>
      {:else if b.kind === 'h'}<h4>{b.text}</h4>
      {:else}<p class="li">{#if b.label}<b>{b.label}</b>{' '}{/if}{b.text}</p>{/if}
    {/each}
  </div>
{/snippet}

<PaneHeader title="Updates" subtitle="See what changed before you install. Your backups carry on." />

{#if hasOffer}
  <Group>
    <div class="news">
      <div class="title">{phase === 'ready' ? `Glaze ${offer.version} is ready to install` : `Glaze ${offer.version} is available`}</div>
      <div class="sub">Released Dec 20, 2026.{phase === 'ready' ? ' Glaze reopens in a few seconds. If you choose Later, it installs the next time Glaze quits.' : ''}</div>
      {@render notes(offer.notes)}
    </div>
    <div class="news">
      <p class="sub">Backups keep running during the update. Your folders, settings and recovery keys stay as they are.</p>
      {#if phase === 'downloading'}
        <div class="actions"><span class="sub">Downloading Glaze {offer.version}…</span><span></span><Button small onclick={() => (phase = 'available')}>Cancel</Button></div>
      {:else}
        <div class="actions">
          {#if phase === 'available'}<Button small onclick={() => (phase = 'idle')}>Skip This Version</Button>{/if}
          <span></span>
          <Button small onclick={() => (phase = 'idle')}>Later</Button>
          <Button small variant="primary" onclick={phase === 'ready' ? () => (phase = 'updated') : install}>Install and Relaunch</Button>
        </div>
      {/if}
    </div>
  </Group>
{:else if phase === 'updated'}
  <Group>
    <div class="news">
      <div class="title">Glaze was updated to {offer.version}</div>
      <div class="sub">You had 0.1.0. Here’s what changed.</div>
      {@render notes(offer.notes)}
    </div>
  </Group>
{/if}

<Group>
  <Row title="Glaze {version}" subtitle={status}>
    {#snippet trailing()}
      <Button small onclick={() => (showsAll = !showsAll)}>Release Notes…</Button>
      <Button small onclick={check} disabled={hasOffer || phase === 'checking'}>Check Now</Button>
    {/snippet}
  </Row>
</Group>

{#if showsAll}
  <Group title="Release Notes (a sheet in the app)">
    <div class="news"><div class="title">Glaze 0.2.0 — 2026-12-20</div>{@render notes(offer.notes)}</div>
    <div class="news"><div class="title">Glaze 0.1.0 — 2026-12-12</div>{@render notes(older)}</div>
  </Group>
{/if}

<Group title="Automatic Updates" footer="Glaze checks about once a day and asks before installing, unless you turn on automatic installs. Every update must carry the developer's signature, or it isn't installed. Checks go only to Glaze's own releases and send the app's version, nothing about your backups.">
  <Row title="Check for updates automatically">
    {#snippet trailing()}<Toggle checked={auto} onchange={(v) => (auto = v)} />{/snippet}
  </Row>
  <Row title="Download and install updates automatically">
    {#snippet trailing()}<Toggle checked={download && auto} onchange={(v) => (download = v)} />{/snippet}
  </Row>
</Group>

<style>
  .news { padding: 10px 12px; display: flex; flex-direction: column; gap: 6px; }
  .news + .news { border-top: 1px solid var(--separator, rgba(0, 0, 0, 0.08)); }
  .title { font-weight: 600; font-size: 13px; }
  .sub { color: var(--secondary-label, rgba(0, 0, 0, 0.5)); font-size: 12px; margin: 0; }
  .notes { display: flex; flex-direction: column; gap: 4px; margin-top: 4px; }
  .notes p { margin: 0; font-size: 13px; }
  .notes .li { padding-left: 14px; position: relative; }
  .notes .li::before { content: '•'; position: absolute; left: 3px; opacity: 0.5; }
  .notes h4 { margin: 4px 0 0; font-size: 12px; font-weight: 600; }
  .actions { display: flex; gap: 8px; align-items: center; }
  .actions span:empty { flex: 1; }
</style>
