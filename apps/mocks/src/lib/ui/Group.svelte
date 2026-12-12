<script lang="ts">
  import type { Snippet } from 'svelte';
  import { usePlatform } from '../model/platform';
  let { title, footer, children, trailing }: { title?: string; footer?: string; children: Snippet; trailing?: Snippet } = $props();
  /** Windows has no group footers: the text is a card's description. Where the caller hasn't moved it there, it sits under the label. */
  const win = usePlatform() === 'windows';
</script>

<section class="g-group">
  {#if title || trailing}
    <header><h3>{title ?? ''}</h3>{#if trailing}{@render trailing()}{/if}</header>
  {/if}
  {#if win && footer}<p class="footer top">{footer}</p>{/if}
  <div class="body">{@render children()}</div>
  {#if footer && !win}<p class="footer">{footer}</p>{/if}
</section>

<style>
  .g-group { display: flex; flex-direction: column; gap: 6px; }
  header { display: flex; align-items: end; justify-content: space-between; gap: 8px; padding: 0 4px; }
  h3 { margin: 0; font-size: var(--fs-head); font-weight: 600; color: var(--text); }
  .body { background: var(--bg-group); border-radius: var(--r-md); overflow: hidden; }
  .footer { margin: 0; padding: 0 4px; font-size: var(--fs-small); color: var(--text-2); }
  .body > :global(.g-row + .g-row) { box-shadow: inset 0 1px 0 var(--separator); }

  :global(.p-macos) .body { box-shadow: inset 0 0 0 .5px var(--separator); }
  :global(.p-macos) header { padding: 0 10px; }
  :global(.p-macos) .footer { padding: 0 10px; }
  :global(.p-windows) .g-group { gap: 4px; }
  :global(.p-windows) h3 { font-weight: 600; margin-bottom: 4px; }
  :global(.p-windows) header { padding: 0 1px; }
  :global(.p-windows) .footer.top { padding: 0 1px; margin: -2px 0 4px; }
  :global(.p-windows) .body { background: transparent; display: flex; flex-direction: column; gap: 3px; border-radius: 0; overflow: visible; }
  :global(.p-windows) .body > :global(.g-row) { background: var(--bg-group); border-radius: var(--r-md); box-shadow: 0 0 0 1px var(--border) !important; }
  :global(.p-linux) .body { box-shadow: 0 0 0 1px var(--border), 0 1px 3px rgba(0,0,6,.06); }
  :global(.p-linux) h3 { font-weight: 700; }
  :global(.p-ios) header { padding: 0 16px; }
  :global(.p-ios) h3 { font-size: 13px; font-weight: 400; text-transform: uppercase; color: var(--text-2); }
  :global(.p-ios) .footer { padding: 0 16px; }
  :global(.p-ios) .body > :global(.g-row + .g-row) { box-shadow: inset 52px 0 0 var(--bg-group), inset 0 .5px 0 var(--separator); }
</style>
