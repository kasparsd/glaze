<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  let {
    variant = 'secondary', icon, small = false, full = false, disabled = false, type = 'button', onclick, children,
  }: {
    variant?: 'primary' | 'secondary' | 'plain' | 'destructive';
    icon?: string; small?: boolean; full?: boolean; disabled?: boolean; type?: 'button' | 'submit';
    onclick?: () => void; children?: Snippet;
  } = $props();
</script>

<button {type} class="g-btn {variant}" class:small class:full {disabled} {onclick}>
  {#if icon}<Icon name={icon} size={small ? 13 : 15} />{/if}
  {#if children}<span>{@render children()}</span>{/if}
</button>

<style>
  .g-btn {
    display: inline-flex; align-items: center; justify-content: center; gap: 6px;
    min-height: var(--control-h); padding: 0 12px; border-radius: var(--r-sm);
    border: 1px solid var(--control-border); background: var(--control-bg);
    cursor: default; white-space: nowrap; font-weight: 500; transition: filter .1s, background .1s;
  }
  .g-btn:hover { filter: brightness(.97); }
  .g-btn:active { filter: brightness(.92); }
  .g-btn:disabled { opacity: .45; pointer-events: none; }
  .full { width: 100%; }
  .small { min-height: calc(var(--control-h) - 4px); padding: 0 9px; font-size: var(--fs-small); }
  .primary { background: var(--accent); color: var(--accent-text); border-color: transparent; }
  .plain { background: transparent; border-color: transparent; color: var(--accent); padding: 0 6px; }
  .plain:hover { background: var(--bg-hover); filter: none; }
  .destructive { color: var(--error); }

  /* macOS: compact push buttons with a subtle shadow. */
  :global(.p-macos) .g-btn { font-weight: 400; box-shadow: 0 .5px 1px rgba(0,0,0,.12); padding: 0 10px; }
  :global(.p-macos) .g-btn.plain { box-shadow: none; }
  /* Windows: elevation via bottom border on accent buttons. */
  :global(.p-windows) .g-btn { font-weight: 400; border-bottom-color: rgba(0,0,0,.16); }
  :global(.p-windows) .g-btn.primary { border: 1px solid rgba(255,255,255,.08); border-bottom-color: rgba(0,0,0,.4); }
  /* GNOME: flat pill-ish buttons, bold labels. */
  :global(.p-linux) .g-btn { font-weight: 700; border: none; padding: 0 16px; border-radius: 8px; }
  :global(.p-linux) .g-btn.destructive { background: color-mix(in srgb, var(--error) 14%, transparent); }
  /* iOS: large filled capsules. */
  :global(.p-ios) .g-btn { border-radius: 999px; font-weight: 600; padding: 0 20px; min-height: 50px; border: none; }
  :global(.p-ios) .g-btn.small { min-height: 34px; padding: 0 14px; font-size: 15px; }
  :global(.p-ios) .g-btn.secondary { background: var(--accent-soft); color: var(--accent); }
  :global(.p-ios) .g-btn.plain { min-height: 0; padding: 0; font-weight: 400; }
</style>
