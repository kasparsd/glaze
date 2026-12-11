<script lang="ts">
  import { Badge, Button, Callout, Group, Row, TextField, Toggle } from '../../ui';
  import { check, skippedFolders, skippedTypes, type SkipGroup } from '../../model/excludes';
  import { store } from '../../model/store.svelte';
  import { buttonLabel, homePath, usePlatform } from '../../model/platform';
  import type { ExcludeRule } from '../../model/types';
  import PaneHeader from './PaneHeader.svelte';

  /** `embedded` in a backup's page, which has its own heading; `upload` words it for Backblaze. */
  let { embedded = false, upload = false }: { embedded?: boolean; upload?: boolean } = $props();

  const p = usePlatform();

  // "Why isn't this file backed up?" is the question people actually have.
  let probe = $state('');
  const verdict = $derived(probe.trim() ? check(p, probe, store.rules, store.keptDefaults) : null);

  const sections = [
    { kind: 'type', title: 'Skip These File Types', list: skippedTypes(p), placeholder: '.psd', add: 'Add File Type' },
    { kind: 'folder', title: 'Skip These Folders & Files', list: skippedFolders(p), placeholder: 'node_modules', add: 'Add Folder' },
  ] as const;
  let draft = $state<Record<ExcludeRule['kind'], string>>({ type: '', folder: '' });

  function add(kind: ExcludeRule['kind'], event?: Event) {
    event?.preventDefault();
    store.addRule(kind, draft[kind]);
    draft[kind] = '';
  }
</script>

{#if !embedded}<PaneHeader title="Exclusions" subtitle="Glaze never uploads files that match these." />{/if}

<Group title="Is this file skipped?">
  <div class="probe">
    <TextField icon="search" placeholder={homePath(p, ['Downloads', 'installer.dmg'])} bind:value={probe} />
    {#if verdict}
      <Callout tone={verdict.skipped ? 'warn' : 'ok'} title={verdict.skipped ? 'Skipped' : 'Included'}>{verdict.why}</Callout>
    {/if}
  </div>
</Group>

{#snippet entry(g: SkipGroup, toggle: boolean)}
  <div class="entry">
    <span class="text">
      <span>{g.label}</span>
      <span class="patterns">{g.patterns}</span>
    </span>
    {#if toggle}
      <Toggle checked={!store.keptDefaults.includes(g.id)} onchange={() => store.toggleDefault(g.id)} label="Skip {g.label}" />
    {:else}
      <Badge>Always</Badge>
    {/if}
  </div>
{/snippet}

{#each sections as s (s.kind)}
  <Group
    title={buttonLabel(p, s.title)}
    footer={`On means skipped. Turn one off to ${upload ? 'upload those files' : 'back those files up'}.${p === 'linux' ? '' : ' “Always” rules come from Backblaze and can’t be turned off.'}`}
  >
    {#each s.list.fixed as g (g.id)}{@render entry(g, false)}{/each}
    {#each s.list.defaults as g (g.id)}{@render entry(g, true)}{/each}
    {#each store.rules.filter((r) => r.kind === s.kind) as r (r.id)}
      <Row title={r.label} subtitle={r.pattern}>
        {#snippet trailing()}<Toggle checked={r.enabled} onchange={() => store.toggleRule(r.id)} label="Skip {r.label}" />{/snippet}
      </Row>
    {/each}
    <form class="add" onsubmit={(e) => add(s.kind, e)}>
      <span class="field"><TextField placeholder={s.placeholder} bind:value={draft[s.kind]} /></span>
      <Button small icon="plus" disabled={!draft[s.kind].trim()} onclick={() => add(s.kind)}>{buttonLabel(p, s.add)}</Button>
    </form>
  </Group>
{/each}

<style>
  .probe { display: flex; flex-direction: column; gap: 10px; padding: 12px; }
  .add { display: flex; align-items: center; gap: 8px; padding: var(--row-pad); box-shadow: inset 0 1px 0 var(--separator); }
  .field { flex: 1; min-width: 0; }
  /* Not a Row: these lists have to wrap rather than truncate. */
  .entry { display: flex; align-items: center; gap: 12px; padding: var(--row-pad); }
  .entry + .entry, .entry + :global(.g-row) { box-shadow: inset 0 1px 0 var(--separator); }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .patterns { font-size: var(--fs-small); color: var(--text-2); line-height: 1.45; }
  :global(.p-macos) .entry, :global(.p-macos) .add { padding: 7px 10px; }
  :global(.p-linux) .entry, :global(.p-linux) .add { padding: 8px 14px; }
  :global(.p-windows) .probe,
  :global(.p-windows) .add,
  :global(.p-windows) .entry { background: var(--bg-group); border-radius: var(--r-md); box-shadow: 0 0 0 1px var(--border); padding: 12px 16px; }
</style>
