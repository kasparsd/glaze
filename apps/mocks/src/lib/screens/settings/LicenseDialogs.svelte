<script lang="ts">
  /**
   * The one alert Settings › License can show (SwiftUI `.alert`; HIG, Alerts): Remove License…. The
   * default is the safe button, and Remove is destructive. A glaze://license link has no alert: it
   * fills the Enter License field and waits for Add License.
   */
  import { Button } from '../../ui';
  import { license } from '../../model/license.svelte';
  import { modal } from '../../ui/modal';
</script>

{#if license.removing}
  <div class="scrim" use:modal>
    <div class="alert" role="alertdialog" aria-label="Remove the license from this Mac?">
      <strong>Remove the license from this Mac?</strong>
      <p>Glaze works the same without it. You can add it again from your license email.</p>
      <Button variant="destructive" onclick={() => license.remove()}>Remove</Button>
      <Button onclick={() => (license.removing = false)}>Cancel</Button>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 50; display: grid; place-items: center; background: rgba(0,0,0,.2); }
  .alert { background: var(--bg-window); box-shadow: var(--shadow-window), 0 0 0 .5px var(--border); color: var(--text); display: flex; flex-direction: column; gap: 8px; box-sizing: border-box; width: 270px; padding: 20px; border-radius: 18px; text-align: center; }
  .alert p { margin: 0; font-size: 12px; color: var(--text-2); }
  .alert strong { font-size: 13px; }
  /* Alerts stack their buttons on macOS. */
  .alert :global(.g-btn) { width: 100%; }
</style>
