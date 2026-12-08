<script lang="ts">
  /** The "Set Up Glaze" window (GlazeApp.swift: `Window("Set Up Glaze", id: "setup")`, content size 500 × 440). macOS 26 draws windows with large concentric corners.. */
  import type { Snippet } from 'svelte';
  import { setup } from '../../model/setup.svelte';
  import { recoveryKeyNotSavedDetail, recoveryKeyNotSavedTitle } from '../../model/contract';
  let { children, onclose }: { children: Snippet; onclose?: () => void } = $props();
  /** The red button: asks first while a recovery key is unconfirmed (the app shows an NSAlert). */
  function close() { if (setup.requestClose()) { setup.reset(); onclose?.(); } }
  function closeAnyway() { setup.closeAnyway(); onclose?.(); }
</script>

<div class="win" role="dialog" aria-label="Set Up Glaze">
  <div class="title">
    <div class="lights"><button class="r" aria-label="Close" onclick={close}></button><span class="y dim"></span><span class="g dim"></span></div>
    <strong>Set Up Glaze</strong>
  </div>
  <div class="body">{@render children()}</div>
  {#if setup.closePrompt}
    <div class="scrim">
      <div class="alert" role="alertdialog" aria-label={recoveryKeyNotSavedTitle}>
        <strong>{recoveryKeyNotSavedTitle}</strong>
        <p>{recoveryKeyNotSavedDetail}</p>
        <button class="primary" onclick={() => setup.showKeyAgain()}>Show Key Again</button>
        <button onclick={closeAnyway}>Close Anyway</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .win { position: relative; width: 500px; border-radius: var(--r-win); overflow: hidden; background: var(--bg-window); box-shadow: var(--shadow-window); }
  .title { position: relative; height: 44px; display: grid; place-items: center; background: var(--bg-window); }
  .title strong { font-size: 13px; font-weight: 600; }
  .lights { position: absolute; left: 18px; top: 16px; display: flex; gap: 8px; }
  .lights span { width: 12px; height: 12px; border-radius: 50%; box-shadow: inset 0 0 0 .5px rgba(0,0,0,.15); }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  .dim { background: var(--text-3); opacity: .5; }
  .body { min-height: 300px; }
  .lights button { padding: 0; border: 0; }
  .scrim { position: absolute; inset: 0; display: grid; place-items: center; background: rgba(0,0,0,.25); }
  .alert { width: 300px; padding: 20px; border-radius: 18px; background: var(--bg-window); box-shadow: var(--shadow-window); display: flex; flex-direction: column; gap: 8px; }
  .alert p { margin: 0 0 6px; font-size: 12px; color: var(--text-2); }
  .alert button { padding: 6px 0; border: 0; border-radius: 999px; background: var(--bg-selected); color: var(--text); font: inherit; font-size: 13px; }
  .alert button.primary { background: var(--accent); color: var(--accent-text); }
</style>
