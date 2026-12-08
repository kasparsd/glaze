<script lang="ts">
  /**
   * An inline notice. Fluent calls it an InfoBar (close X at the end), GNOME
   * an AdwBanner-like strip; on Apple platforms it is a tinted inset box.
   */
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  let { tone = 'warn', title, children, actions, ondismiss }: {
    tone?: 'warn' | 'error' | 'info' | 'ok'; title: string; children?: Snippet; actions?: Snippet; ondismiss?: () => void;
  } = $props();
  const icon = $derived({ warn: 'alert-triangle', error: 'alert-circle', info: 'info', ok: 'check-circle' }[tone]);
</script>

<div class="g-callout tone-{tone === 'info' ? 'busy' : tone}" role={tone === 'error' || tone === 'warn' ? 'alert' : 'status'}>
  <Icon name={icon} size={18} />
  <div class="text">
    <strong>{title}</strong>
    {#if children}<p>{@render children()}</p>{/if}
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </div>
  {#if ondismiss}
    <button class="close" aria-label="Dismiss" onclick={ondismiss}><Icon name="x" size={14} /></button>
  {/if}
</div>

<style>
  .g-callout {
    position: relative; display: flex; gap: 10px; padding: 12px 14px; border-radius: var(--r-md);
    background: color-mix(in srgb, var(--tone) 10%, var(--bg-group)); color: var(--text);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--tone) 22%, transparent);
  }
  .g-callout > :global(.g-icon) { color: var(--tone); margin-top: 1px; }
  .text { display: flex; flex-direction: column; gap: 3px; min-width: 0; flex: 1; }
  strong { font-weight: 600; }
  p { margin: 0; color: var(--text-2); font-size: var(--fs-small); line-height: 1.4; }
  .actions { display: flex; gap: 8px; margin-top: 6px; flex-wrap: wrap; }
  .close { align-self: flex-start; border: 0; background: none; color: var(--text-2); width: 26px; height: 26px; border-radius: var(--r-sm); display: grid; place-items: center; margin: -4px -6px 0 0; cursor: default; }
  .close:hover { background: var(--bg-hover); }
  :global(.p-windows) .g-callout { border-radius: var(--r-sm); background: color-mix(in srgb, var(--tone) 12%, var(--bg-content)); box-shadow: 0 0 0 1px var(--border); }
  :global(.p-windows) .g-callout > :global(.g-icon) { color: var(--tone); fill: none; stroke: currentColor; }
  :global(.p-linux) .g-callout { border-radius: var(--r-md); box-shadow: none; background: color-mix(in srgb, var(--tone) 16%, var(--bg-window)); }
</style>
