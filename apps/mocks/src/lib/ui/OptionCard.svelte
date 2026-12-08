<script lang="ts">
  /**
   * One choice among a few, as a card with a radio: "where should backups go",
   * "continue that backup or start a new one". Wrap the cards in a
   * role="radiogroup" element.
   */
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  let { title, description, icon, selected = false, disabled = false, onselect, badge }: {
    title: string; description?: string; icon?: string; selected?: boolean; disabled?: boolean;
    onselect?: () => void; badge?: Snippet;
  } = $props();
</script>

<button class="g-option" class:selected role="radio" aria-checked={selected} {disabled} onclick={onselect}>
  {#if icon}<span class="lead"><Icon name={icon} size={18} /></span>{/if}
  <span class="text">
    <span class="title">{title}{#if badge}{@render badge()}{/if}</span>
    {#if description}<span class="desc">{description}</span>{/if}
  </span>
  <span class="radio" aria-hidden="true"></span>
</button>

<style>
  .g-option {
    display: flex; align-items: center; gap: 12px; width: 100%; padding: 12px 14px; text-align: left; cursor: default;
    color: var(--text); background: var(--bg-group); border: 0; border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .g-option:hover:not(:disabled) { background: var(--bg-hover); }
  .g-option:disabled { opacity: .5; }
  .selected { background: var(--accent-soft) !important; box-shadow: inset 0 0 0 2px var(--accent); }
  .lead { display: grid; place-items: center; color: var(--accent); }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .title { font-weight: 600; display: flex; align-items: center; gap: 8px; }
  .desc { font-size: var(--fs-small); color: var(--text-2); line-height: 1.4; }
  .radio { flex: none; width: 16px; height: 16px; border-radius: 50%; box-shadow: inset 0 0 0 1.5px var(--text-3); }
  .selected .radio { background: radial-gradient(var(--accent) 0 4px, transparent 4.5px); box-shadow: inset 0 0 0 1.5px var(--accent); }
  :global(.p-windows) .g-option { border-radius: var(--r-sm); background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); }
  :global(.p-windows) .selected { box-shadow: inset 0 0 0 1px var(--accent), 0 0 0 1px var(--accent); }
  :global(.p-linux) .g-option { box-shadow: 0 0 0 1px var(--border); }
  :global(.p-linux) .selected { box-shadow: inset 0 0 0 2px var(--accent); }
  :global(.p-linux) .title { font-weight: 700; }
</style>
