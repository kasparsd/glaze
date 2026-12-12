<script lang="ts">
  /**
   * WinUI ContentDialog (Windows only): a smoke layer over the window it belongs to, then a card with a title, content and a
   * footer band of equal-width buttons. Primary and close sit side by side, primary on the left; the default button is the
   * accent one, so a dialog that asks about something destructive makes Cancel the default (`defaultButton="close"`).
   */
  import type { Snippet } from 'svelte';
  import { modal } from './modal';
  let { title, primary, close, defaultButton = 'primary', primaryDisabled = false, onprimary, onclose, children }: {
    title: string; primary: string; close: string; defaultButton?: 'primary' | 'close'; primaryDisabled?: boolean;
    onprimary?: () => void; onclose?: () => void; children: Snippet;
  } = $props();
</script>

<div class="smoke" use:modal>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title}>
    <div class="content">
      <h2>{title}</h2>
      {@render children()}
    </div>
    <div class="buttons">
      <button class:accent={defaultButton === 'primary'} data-focus={defaultButton === 'primary' ? '' : undefined} disabled={primaryDisabled} onclick={onprimary}>{primary}</button>
      <button class:accent={defaultButton === 'close'} data-focus={defaultButton === 'close' ? '' : undefined} onclick={onclose}>{close}</button>
    </div>
  </div>
</div>

<style>
  .smoke { position: absolute; inset: 0; z-index: 50; display: grid; place-items: center; background: rgba(0,0,0,.3); border-radius: inherit; }
  :global(.p-windows.dark) .smoke { background: rgba(0,0,0,.5); }
  .dialog {
    width: 520px; max-width: calc(100% - 48px); box-sizing: border-box; border-radius: 8px; overflow: hidden;
    background: var(--popover-bg); color: var(--text); box-shadow: var(--shadow-window);
  }
  .content { padding: 24px; display: flex; flex-direction: column; gap: 12px; }
  h2 { margin: 0 0 4px; font-size: 20px; font-weight: 600; line-height: 28px; }
  .buttons { display: flex; gap: 8px; padding: 24px; background: var(--layer); border-top: 1px solid var(--separator-strong); }
  .buttons button {
    flex: 1; min-height: 32px; padding: 0 12px; border: 1px solid var(--control-border); border-bottom-color: rgba(0,0,0,.16); border-radius: 4px;
    background: var(--control-bg); color: var(--text); font: inherit; cursor: default;
  }
  .buttons button.accent { background: var(--accent); color: var(--accent-text); border-color: rgba(255,255,255,.08); border-bottom-color: rgba(0,0,0,.4); }
  .buttons button:disabled { opacity: .45; pointer-events: none; }
</style>
