<script lang="ts">
  /**
   * Step 4: name this computer. Defaults to the machine's own name. If the
   * account already has a backup with that name, offer to continue it (only
   * where the destination can adopt a backup) or start a new one.
   */
  import { Button, Icon, OptionCard, TextField } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { label, thisComputer, usePlatform } from '../../model/platform';
  import type { Destination, DesktopPlatform } from '../../model/types';

  let { destination, name: initial, existing, oncontinue }: {
    destination?: Destination;
    /** Defaults to the platform's machine name. */
    name?: string;
    /** Backup names the account already has. Defaults to the store's. */
    existing?: string[];
    oncontinue?: (r: { name: string; adopt: boolean }) => void;
  } = $props();

  const p = usePlatform();
  const dest = $derived(destination ?? store.destination);
  const taken = $derived(existing ?? store.existingBackups);
  // svelte-ignore state_referenced_locally
  let name = $state(initial ?? thisComputer((p === 'ios' ? 'macos' : p) as DesktopPlatform).name);
  let choice = $state<'continue' | 'new'>('continue');

  const clash = $derived(taken.some((n) => n.toLowerCase() === name.trim().toLowerCase()));
  // Where a backup can't be adopted, the name has to be different to start a new one.
  const blocked = $derived(clash && !dest.adoptBackup);
  const adopt = $derived(clash && dest.adoptBackup && choice === 'continue');
</script>

<div class="name">
  <Icon name="laptop" size={40} />
  <h3>Name this computer</h3>
  <p>This is how it appears in your backups and on your other devices.</p>

  <form class="form" onsubmit={(e) => { e.preventDefault(); if (name.trim() && !blocked) oncontinue?.({ name: name.trim(), adopt }); }}>
    <TextField label="Computer name" name="computer-name" bind:value={name} invalid={blocked} />

    {#if clash && dest.adoptBackup}
      <p class="found">There’s already a backup called “{name.trim()}” on this account.</p>
      <div class="options" role="radiogroup" aria-label="Existing backup">
        <OptionCard
          title="Continue that backup"
          description="Keeps its files and history. Only what changed since is uploaded."
          selected={choice === 'continue'}
          onselect={() => (choice = 'continue')}
        />
        <OptionCard
          title="Start a new one"
          description={dest.licencePerBackup ? 'Uploads everything again, and uses another licence.' : 'Uploads everything again.'}
          selected={choice === 'new'}
          onselect={() => (choice = 'new')}
        />
      </div>
    {:else if blocked}
      <p class="error" role="alert">A backup called “{name.trim()}” is already on {dest.name}. Choose a different name.</p>
    {/if}

    <Button variant="primary" full type="submit" disabled={!name.trim() || blocked}>{label(p, adopt ? 'Continue backup' : 'Continue')}</Button>
  </form>
</div>

<style>
  .name { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 24px 16px; max-width: 380px; margin: 0 auto; color: var(--accent); }
  h3 { margin: 8px 0 0; font-size: calc(var(--fs) + 5px); font-weight: 600; color: var(--text); }
  .name > p { margin: 0; color: var(--text-2); }
  .form { display: flex; flex-direction: column; gap: 10px; width: 100%; margin-top: 12px; text-align: left; color: var(--text); }
  .found { margin: 0; color: var(--text-2); font-size: var(--fs-small); }
  .error { margin: 0; color: var(--error); font-size: var(--fs-small); }
  .options { display: flex; flex-direction: column; gap: 8px; }
</style>
