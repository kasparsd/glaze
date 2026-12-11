<script lang="ts">
  // Future: custom icon colours as a paid perk. The shape never changes.
  import { Badge, Button, Group, Icon, Logo, Row } from '../../ui';
  import { iconColor, palettes } from '../../model/iconColor.svelte';
  import { usePlatform } from '../../model/platform';

  const p = usePlatform();
</script>

<Group title="Icon colour" footer={p === 'macos'
  ? 'Changes the logo inside Glaze. The icon in Finder stays Caramel.'
  : 'Changes the colour of the Glaze icon.'}>
  {#snippet trailing()}<Badge tone="warn">Future</Badge>{/snippet}
  <div class="swatches" role="radiogroup" aria-label="Icon colour">
    {#each palettes as c (c.id)}
      {@const locked = c.paid && !iconColor.paid}
      <button role="radio" aria-checked={iconColor.id === c.id} aria-label="{c.name}{locked ? ', paid plan' : ''}"
        class:on={iconColor.id === c.id} disabled={locked} onclick={() => (iconColor.id = c.id)}>
        <Logo size={36} colour={c.id} />
        <span>{#if locked}<Icon name="lock" size={10} />{/if}{c.name}</span>
      </button>
    {/each}
  </div>
  {#if !iconColor.paid}
    <Row title="More colours come with a paid plan">
      {#snippet trailing()}<Button onclick={() => (iconColor.paid = true)}>Upgrade…</Button>{/snippet}
    </Row>
  {/if}
</Group>

<style>
  .swatches { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 4px; padding: 10px; }
  button { display: flex; flex-direction: column; align-items: center; gap: 5px; padding: 5px 2px; min-width: 62px;
    background: none; border: 0; border-radius: 8px; color: var(--text); font-size: var(--fs-small); }
  button.on { background: var(--accent-soft); box-shadow: inset 0 0 0 2px var(--accent); }
  button:disabled { color: var(--text-2); }
  button:disabled :global(svg:first-child) { opacity: .55; }
  button span { display: flex; align-items: center; gap: 3px; }
</style>
