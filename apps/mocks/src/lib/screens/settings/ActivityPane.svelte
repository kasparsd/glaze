<script lang="ts">
  import { Button, Callout, Group, Row } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { usePlatform } from '../../model/platform';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';

  const p = usePlatform();
  const issues = $derived(store.issuesOn(p));
  const icons = { backup: 'upload', restore: 'download', issue: 'alert-triangle', settings: 'sliders', drive: 'hard-drive' };
</script>

<PaneHeader title="Activity" subtitle="What Glaze did recently, and anything waiting on you." />

{#if issues.length}
  <div class="issues">
    {#each issues as i (i.id)}
      <Callout tone={i.severity === 'error' ? 'error' : 'warn'} title={i.title}>
        {i.detail}
        {#snippet actions()}
          {#if i.action}<Button small variant="primary" onclick={() => store.resolve(i.id)}>{i.action.label}</Button>{/if}
          <Button small variant="plain" onclick={() => store.resolve(i.id)}>Dismiss</Button>
        {/snippet}
      </Callout>
    {/each}
  </div>
{:else if store.signedIn}
  <Callout tone="ok" title="Nothing needs your attention">Glaze will let you know if something does.</Callout>
{/if}

<Group title="Recent">
  {#each store.activity as a (a.id)}
    <Row title={a.title} subtitle={a.detail} icon={icons[a.kind]}>
      {#snippet trailing()}<span class="when">{f.ago(a.at, store.now)}</span>{/snippet}
    </Row>
  {/each}
</Group>

<style>
  .issues { display: flex; flex-direction: column; gap: 8px; }
  .when { font-size: var(--fs-small); white-space: nowrap; }
</style>
