<script lang="ts">
  /**
   * Settings › Updates on Windows (apps/glaze-windows: Settings/UpdatesPage.xaml; wording in Glaze.Core/Updates.cs; docs/approach/app-updates.md).
   * The macOS pane's fixed order, built from WinUI controls: news first, only when there is some (an InfoBar, with the release notes in a
   * SettingsExpander under it), then this computer's version with Check for updates, then every release, then the automatic-update
   * switches. The bar's × is “Later”. Fixture data only: nothing here is wired to an updater.
   */
  import { Button, Expander, Group, Icon, InfoBar, ProgressRing, Row, Toggle } from '../../ui';
  import { engineNote, footer, releaseTitle, winUpdates as u, type NoteBlock } from '../../model/updates.svelte';
  import PaneHeader from './PaneHeader.svelte';

  const news = $derived(u.showsNews ? u.news : null);
  const checking = $derived(u.phase === 'checking');
</script>

{#snippet notes(blocks: NoteBlock[], empty?: string)}
  <div class="notes">
    {#if !blocks.length && empty}<p class="empty">{empty}</p>{/if}
    {#each blocks as b}
      {#if b.kind === 'p'}<p>{b.text}</p>
      {:else if b.kind === 'h'}<h4>{b.text}</h4>
      {:else}<p class="li"><span class="dot" aria-hidden="true">•</span><span>{#if b.label}<b>{b.label}</b>{' '}{/if}{b.text}</span></p>{/if}
    {/each}
  </div>
{/snippet}

<PaneHeader title="Updates" />

<div class="stack">
  {#if u.engineNewer}<InfoBar severity="warning" title="Update Glaze to see everything" message={engineNote} />{/if}

  {#if news}
    <!-- The bar's close button is “Later”. A long message starts under the title, then the content, then the button. -->
    <InfoBar stacked={!!news.message} severity={news.severity} title={news.title} message={news.message || undefined} closable={news.closable} onclose={() => u.closeNews()} progress={news.progress}>
      {#snippet below()}
        {#if news.skip}<button class="link" onclick={() => u.respond('skip')}>Skip this version</button>{/if}
      {/snippet}
      {#snippet action()}
        {#if news.primary === 'download'}<Button variant="primary" onclick={() => u.respond('download')}>Download and install</Button>
        {:else if news.primary === 'restart'}<Button variant="primary" onclick={() => u.respond('restart')}>Restart to update</Button>
        {:else if news.primary === 'retry'}<Button variant="primary" onclick={() => u.respond('retry')}>Try again</Button>
        {:else if news.primary === 'cancel'}<Button onclick={() => u.respond('cancel')}>Cancel</Button>{/if}
      {/snippet}
    </InfoBar>
    {#each u.newsNotes as n (n.header)}
      <Expander title={n.header} subtitle={n.description}>{@render notesCard(n.blocks, n.empty)}</Expander>
    {/each}
  {/if}

  <!-- This computer's version, the last check and Check for updates, as in Windows Update. -->
  <Group>
    <Row icon="refresh" title={u.versionHeader} subtitle={u.status}>
      {#snippet trailing()}
        {#if checking}<ProgressRing label="Checking for updates" />{/if}
        {#if !u.unavailable}<Button variant={news ? 'secondary' : 'primary'} disabled={!u.checkEnabled} onclick={() => u.check()}>Check for updates</Button>{/if}
      {/snippet}
    </Row>
  </Group>

  {#if u.history.length}
    <Expander title="Release notes" subtitle="Every release of Glaze up to this version." icon="file" expanded={false}>
      {#each u.history as r (r.version)}
        <div class="release"><div class="rtitle">{releaseTitle(r)}</div>{@render notes(r.blocks)}</div>
      {/each}
    </Expander>
  {/if}
</div>

{#snippet notesCard(blocks: NoteBlock[], empty?: string)}
  <div class="card">{@render notes(blocks, empty)}</div>
{/snippet}

{#if !u.unavailable}
  <div class="auto" class:off={!u.autoCheck}>
    <Group title="Automatic updates">
      <Row title="Check for updates automatically">
        {#snippet trailing()}<Toggle checked={u.autoCheck} onchange={(v) => (u.autoCheck = v)} label="Check for updates automatically" />{/snippet}
      </Row>
      <Row title="Download and install updates automatically">
        {#snippet trailing()}<Toggle checked={u.autoDownload && u.autoCheck} onchange={(v) => (u.autoDownload = v)} label="Download and install updates automatically" />{/snippet}
      </Row>
    </Group>
    <p class="caption">{footer}</p>
  </div>
{/if}

<style>
  .stack { display: flex; flex-direction: column; gap: 4px; }
  .auto { display: flex; flex-direction: column; gap: 8px; }
  .auto :global(.g-group) { gap: 4px; }
  .caption { margin: 0 0 0 1px; font-size: var(--fs-small); color: var(--text-2); }
  /* The second switch is disabled while checking is off (AutoDownloadCard.IsEnabled = AutoCheck). */
  .auto.off :global(.g-group .g-row:last-child) { opacity: .5; pointer-events: none; }
  .link { padding: 0; border: 0; background: none; font: inherit; color: var(--accent); cursor: default; }

  .card { padding: 12px 16px 12px 58px; }
  .release { padding: 12px 16px 12px 58px; }
  .release + .release { border-top: 1px solid var(--border); }
  .rtitle { margin-bottom: 6px; }
  .notes { display: flex; flex-direction: column; gap: 6px; }
  .notes p { margin: 0; user-select: text; }
  .notes .li { display: flex; gap: 8px; margin-left: 4px; }
  .notes .dot { opacity: .7; }
  .notes h4 { margin: 6px 0 0; font-size: 14px; font-weight: 600; }
  .empty { opacity: .7; }
</style>
