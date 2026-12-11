<script lang="ts">
  /**
   * Setup over the Settings window: a window of its own on macOS (apps/glaze-macos SetupWindow.swift),
   * a content dialog on Windows, a dialog on Linux. Clicking outside does nothing, so a half-finished
   * sign-in is only abandoned with Cancel, Escape or the close button.
   */
  import SetupFlow from './SetupFlow.svelte';
  import { setup } from '../model/setup.svelte';
  import { recoveryKeyNotSavedDetail, recoveryKeyNotSavedTitle } from '../model/contract';
  import { buttonLabel, osText, usePlatform } from '../model/platform';
  import { modal } from '../ui/modal';

  const p = usePlatform();

  let { onclose, onrestore }: { onclose: () => void; onrestore?: () => void } = $props();

  /** Asks first while a recovery key is unconfirmed. */
  function cancel() { if (setup.requestClose()) { setup.keepUnfinished(); setup.reset(); onclose(); } }
  /** After the sheet behind has gone inert, which drops focus. */
  const focusSoon = (node: HTMLElement) => { const t = setTimeout(() => node.focus({ preventScroll: true })); return { destroy: () => clearTimeout(t) }; };
  function closeAnyway() { setup.closeAnyway(); onclose(); }
</script>

<svelte:window onkeydown={(e) => { if (e.key !== 'Escape') return; if (setup.closePrompt) setup.showKeyAgain(); else cancel(); }} />

<div class="scrim" class:window={p === 'macos'} use:modal>
  <div class="sheet" role="dialog" aria-modal="true" aria-label="Set up a backup" inert={setup.closePrompt}>
    {#if p === 'macos'}
      <div class="titlebar">
        <button class="close" aria-label="Close" onclick={cancel}></button><span class="dot"></span><span class="dot"></span>
        <strong>Set Up Glaze</strong>
      </div>
    {/if}
    <SetupFlow {onclose} {onrestore} oncancel={cancel} />
  </div>
  {#if setup.closePrompt}
    <div class="scrim over">
      <div class="alert" role="alertdialog" aria-label={recoveryKeyNotSavedTitle}>
        <strong>{recoveryKeyNotSavedTitle}</strong>
        <p>{osText(p, recoveryKeyNotSavedDetail)}</p>
        <!-- HIG, Alerts: with a destructive action, offer Cancel and don't make it the default. -->
        <button class="danger" onclick={closeAnyway}>{buttonLabel(p, 'Close Anyway')}</button>
        <button use:focusSoon onclick={() => setup.showKeyAgain()}>Cancel</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .scrim { position: absolute; inset: 0; z-index: 5; display: grid; place-items: center; background: rgba(0,0,0,.25); }
  .over { z-index: 6; }
  .sheet { width: 500px; max-height: calc(100% - 48px); overflow: auto; background: var(--bg-window); box-shadow: var(--shadow-window), 0 0 0 .5px var(--border); border-radius: var(--r-lg); }
  .sheet > :global(.setup) { min-height: 400px; box-sizing: border-box; }
  :global(.p-macos) .sheet { border-radius: var(--r-win); width: 520px; max-height: calc(100% - 16px); }
  .scrim.window, .scrim.window > .over { background: transparent; }
  .titlebar { position: relative; display: flex; align-items: center; gap: 8px; padding: 12px 14px 4px; }
  .titlebar .close, .titlebar .dot { width: 12px; height: 12px; padding: 0; border: 0; border-radius: 50%; background: var(--bg-selected); }
  .titlebar .close { background: #ff5f57; }
  .titlebar strong { position: absolute; left: 0; right: 0; text-align: center; font-size: 13px; pointer-events: none; }
  :global(.p-windows) .sheet { border-radius: 8px; }
  :global(.p-linux) .sheet { border-radius: 14px; }
  .alert { width: 300px; padding: 20px; border-radius: 18px; background: var(--bg-window); box-shadow: var(--shadow-window); display: flex; flex-direction: column; gap: 8px; }
  .alert p { margin: 0 0 6px; font-size: 12px; color: var(--text-2); }
  .alert button { padding: 6px 0; border: 0; border-radius: 999px; background: var(--bg-selected); color: var(--text); font: inherit; font-size: 13px; }
  .alert button.danger { color: var(--error); }
  /* Windows ContentDialog and AdwAlertDialog put the buttons side by side. */
  :global(.p-windows) .alert, :global(.p-linux) .alert { display: grid; grid-template-columns: 1fr 1fr; width: 380px; }
  :global(.p-windows) .alert > :not(button), :global(.p-linux) .alert > :not(button) { grid-column: 1 / -1; }
  :global(.p-windows) .alert, :global(.p-windows) .alert button { border-radius: 4px; }
  :global(.p-linux) .alert button { border-radius: 8px; font-weight: 700; }
</style>
