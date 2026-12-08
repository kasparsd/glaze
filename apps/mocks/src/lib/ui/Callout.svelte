<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  let { tone = 'warn', title, children, actions }: { tone?: 'warn' | 'error' | 'info' | 'ok'; title: string; children?: Snippet; actions?: Snippet } = $props();
  const icon = $derived({ warn: 'alert-triangle', error: 'alert-circle', info: 'info', ok: 'check-circle' }[tone]);
</script>

<div class="g-callout tone-{tone === 'info' ? 'busy' : tone}">
  <Icon name={icon} size={18} />
  <div class="text">
    <strong>{title}</strong>
    {#if children}<p>{@render children()}</p>{/if}
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </div>
</div>

<style>
  .g-callout {
    display: flex; gap: 10px; padding: 12px 14px; border-radius: var(--r-md);
    background: color-mix(in srgb, var(--tone) 10%, var(--bg-group)); color: var(--text);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--tone) 22%, transparent);
  }
  .g-callout > :global(.g-icon) { color: var(--tone); margin-top: 1px; }
  .text { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  strong { font-weight: 600; }
  p { margin: 0; color: var(--text-2); font-size: var(--fs-small); line-height: 1.4; }
  .actions { display: flex; gap: 8px; margin-top: 6px; }
  :global(.p-windows) .g-callout { border-radius: var(--r-sm); }
</style>
