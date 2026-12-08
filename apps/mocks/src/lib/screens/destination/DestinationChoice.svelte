<script lang="ts">
  /** Step 1: "Where should your backups go?" Backblaze first and selected. */
  import { Button, OptionCard } from '../../ui';
  import { label, usePlatform } from '../../model/platform';
  import type { DestinationKind } from '../../model/types';

  let { value = $bindable<DestinationKind>('backblaze'), oncontinue }: {
    value?: DestinationKind; oncontinue?: (kind: DestinationKind) => void;
  } = $props();
  const p = usePlatform();
</script>

<div class="choice">
  <h3>Where should your backups go?</h3>
  <p>You can’t change this quietly later: moving starts a new backup.</p>
  <div class="options" role="radiogroup" aria-label="Backup destination">
    <OptionCard
      icon="cloud"
      title="Backblaze"
      description="Use your Backblaze Personal Backup subscription. Each computer uses one licence."
      selected={value === 'backblaze'}
      onselect={() => (value = 'backblaze')}
    />
    <OptionCard
      icon="server"
      title="Your own server"
      description="A Glaze server you or someone you trust runs. Free for any number of computers. The server can’t read your files."
      selected={value === 'glaze'}
      onselect={() => (value = 'glaze')}
    />
  </div>
  <Button variant="primary" full onclick={() => oncontinue?.(value)}>{label(p, 'Continue')}</Button>
</div>

<style>
  .choice { display: flex; flex-direction: column; gap: 10px; max-width: 400px; margin: 0 auto; padding: 24px 16px; text-align: left; }
  h3 { margin: 0; text-align: center; font-size: calc(var(--fs) + 5px); font-weight: 600; }
  p { margin: 0 0 6px; text-align: center; color: var(--text-2); font-size: var(--fs-small); }
  .options { display: flex; flex-direction: column; gap: 8px; margin-bottom: 8px; }
</style>
