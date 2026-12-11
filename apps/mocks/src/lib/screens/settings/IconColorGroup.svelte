<script lang="ts">
  // Future: custom icon colours as a paid perk. The shape never changes.
  import { Badge, Button, Group, Logo, Row, Select } from '../../ui';
  import { iconColor, palettes } from '../../model/iconColor.svelte';
  import { usePlatform } from '../../model/platform';

  const p = usePlatform();
</script>

<Group title="Icon colour" footer={p === 'macos'
  ? 'Changes the logo inside Glaze. The icon in Finder stays Caramel.'
  : 'Changes the colour of the Glaze icon.'}>
  {#snippet trailing()}<Badge tone="warn">Future</Badge>{/snippet}
  <Row title="Colour">
    {#snippet trailing()}
      <Logo size={24} colour={iconColor.id} />
      <Select value={iconColor.id} onchange={(v) => (iconColor.id = v as typeof iconColor.id)}
        options={palettes.filter((c) => !c.paid || iconColor.paid).map((c) => ({ value: c.id, label: c.name }))} />
    {/snippet}
  </Row>
  {#if !iconColor.paid}
    <Row title="More colours come with a paid plan">
      {#snippet trailing()}<Button onclick={() => (iconColor.paid = true)}>Upgrade…</Button>{/snippet}
    </Row>
  {/if}
</Group>

