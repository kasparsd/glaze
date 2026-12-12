<script lang="ts">
  /** WinUI SettingsExpander (Windows only): a settings card that opens to rows. `trailing` is the card's own control. */
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  let { title, subtitle, icon, expanded = true, trailing, children }: {
    title: string; subtitle?: string; icon?: string; expanded?: boolean; trailing?: Snippet; children: Snippet;
  } = $props();
  // svelte-ignore state_referenced_locally
  let open = $state(expanded);
</script>

<section class="g-expander" class:open>
  <div class="head">
    {#if icon}<span class="lead"><Icon name={icon} size={20} /></span>{/if}
    <span class="text">
      <span class="title">{title}</span>
      {#if subtitle}<span class="subtitle">{subtitle}</span>{/if}
    </span>
    {#if trailing}<span class="trail">{@render trailing()}</span>{/if}
    <button class="chev" aria-expanded={open} aria-label={open ? `Collapse ${title}` : `Expand ${title}`} onclick={() => (open = !open)}><Icon name={open ? 'chevron-up' : 'chevron-down'} size={14} /></button>
  </div>
  {#if open}<div class="items">{@render children()}</div>{/if}
</section>

<style>
  .g-expander { border-radius: var(--r-md); background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); overflow: hidden; color: var(--text); }
  .head { display: flex; align-items: center; gap: 16px; min-height: 64px; padding: 12px 8px 12px 16px; box-sizing: border-box; }
  .lead { display: grid; place-items: center; color: var(--text); }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .subtitle { font-size: var(--fs-small); color: var(--text-2); }
  .trail { display: flex; align-items: center; gap: 8px; }
  .chev { display: grid; place-items: center; width: 32px; height: 32px; border: 0; border-radius: 4px; background: none; color: var(--text); cursor: default; }
  .chev:hover { background: var(--bg-hover); }
  .items { border-top: 1px solid var(--border); background: var(--layer); }
  .items > :global(* + *) { border-top: 1px solid var(--border); }
</style>
