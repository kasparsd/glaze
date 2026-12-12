<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';

  let {
    title, subtitle, icon, iconTone, chevron = false, onclick, selected = false, nested = false, trailing, children,
  }: {
    title: string; subtitle?: string; icon?: string; iconTone?: string; chevron?: boolean;
    onclick?: () => void; selected?: boolean;
    /** Windows: a row inside a SettingsExpander, indented under its icon. */
    nested?: boolean; trailing?: Snippet; children?: Snippet;
  } = $props();
</script>

<svelte:element
  this={onclick ? 'button' : 'div'}
  class="g-row"
  class:clickable={!!onclick}
  class:selected
  class:nested
  role={onclick ? 'button' : undefined}
  {onclick}
>
  {#if icon}<span class="lead tone-{iconTone ?? 'none'}"><Icon name={icon} size={16} /></span>{/if}
  <span class="text">
    <span class="title">{title}</span>
    {#if subtitle}<span class="subtitle">{subtitle}</span>{/if}
    {#if children}{@render children()}{/if}
  </span>
  {#if trailing}<span class="trail">{@render trailing()}</span>{/if}
  {#if chevron}<Icon name="chevron-right" size={14} class="chev" />{/if}
</svelte:element>

<style>
  .g-row {
    display: flex; align-items: center; gap: 10px; width: 100%; padding: var(--row-pad); min-height: 38px;
    background: transparent; border: 0; text-align: left; color: var(--text);
  }
  .clickable { cursor: default; }
  .clickable:hover { background: var(--bg-hover); }
  .selected { background: var(--accent-soft) !important; }
  .lead { color: var(--tone, var(--text-2)); display: grid; place-items: center; }
  .tone-none { --tone: var(--text-2); }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .subtitle { font-size: var(--fs-small); color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .trail { display: flex; align-items: center; gap: 8px; color: var(--text-2); flex: none; }
  .g-row :global(.chev) { color: var(--text-3); }

  :global(.p-macos) .g-row { min-height: 36px; padding: 7px 10px; }
  :global(.p-macos) .lead { width: 22px; height: 22px; border-radius: 6px; background: var(--tone); color: #fff; }
  :global(.p-macos) .tone-none { background: #8e8e93; }
  :global(.p-macos) .lead :global(.g-icon) { width: 13px; height: 13px; }
  :global(.p-windows) .g-row { min-height: 64px; padding: 12px 16px; gap: 16px; }
  :global(.p-windows) .lead { color: var(--text); }
  :global(.p-windows) .lead :global(.g-icon) { width: 20px; height: 20px; }
  /* A SettingsCard description wraps rather than truncating. */
  :global(.p-windows) .subtitle { color: var(--text-2); white-space: normal; overflow: visible; }
  :global(.p-windows) .g-row.nested { min-height: 52px; padding: 8px 16px 8px 52px; background: transparent; box-shadow: none; border-radius: 0; }
  /* ListView selection: a subtle fill and the accent pill at the left edge. */
  :global(.p-windows) .g-row.selected { position: relative; background: var(--bg-selected) !important; border-radius: 4px; }
  :global(.p-windows) .g-row.selected::before { content: ''; position: absolute; left: 0; top: 50%; height: 16px; margin-top: -8px; width: 3px; border-radius: 2px; background: var(--accent); }
  :global(.p-linux) .g-row { min-height: 52px; padding: 8px 14px; gap: 12px; }
  :global(.p-linux) .lead { color: var(--text); }
  :global(.p-ios) .g-row { min-height: 44px; padding: 10px 16px; gap: 14px; }
  :global(.p-ios) .lead { width: 29px; height: 29px; border-radius: 7px; background: var(--tone); color: #fff; }
  :global(.p-ios) .tone-none { background: #8e8e93; }
  :global(.p-ios) .subtitle { font-size: 15px; }
  :global(.p-ios) .clickable:hover { background: transparent; }
  :global(.p-ios) .clickable:active { background: var(--bg-selected); }
</style>
