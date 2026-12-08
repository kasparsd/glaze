<script lang="ts">
  /** AdwPreferencesDialog: a floating sheet over the dimmed window, panes as view-switcher pages. */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { panes, paneLabel, type PaneId } from '../../screens/settings/panes';

  let { pane, onpane, onclose, children }: {
    pane: PaneId; onpane: (p: PaneId) => void; onclose?: () => void; children: Snippet;
  } = $props();
</script>

<div class="dialog" role="dialog" aria-label="Preferences">
  <header>
    <span class="sp"></span>
    <div class="switcher" role="tablist">
      {#each panes as p (p.id)}
        <button role="tab" aria-selected={p.id === pane} class:active={p.id === pane} onclick={() => onpane(p.id)}>
          <Icon name={p.icon} size={16} /><span>{paneLabel('linux', p.id)}</span>
        </button>
      {/each}
    </div>
    <button class="close" aria-label="Close" onclick={onclose}><Icon name="x" size={12} /></button>
  </header>
  <div class="scroll"><div class="clamp">{@render children()}</div></div>
</div>

<style>
  .dialog { width: 720px; height: 560px; max-width: 100%; max-height: 100%; display: flex; flex-direction: column; border-radius: 18px; background: var(--bg-content); color: var(--text); box-shadow: 0 0 0 1px rgba(0,0,0,.12), 0 12px 48px rgba(0,0,0,.45); overflow: hidden; }
  header { display: flex; align-items: center; gap: 8px; padding: 8px 10px; flex: none; border-bottom: 1px solid var(--separator); }
  .sp { width: 28px; flex: none; }
  .switcher { flex: 1; display: flex; justify-content: center; gap: 2px; }
  .switcher button { display: flex; flex-direction: column; align-items: center; gap: 3px; padding: 6px 10px; min-width: 70px; border: 0; border-radius: 8px; background: none; color: var(--text-2); font-size: 12px; font-weight: 700; cursor: default; }
  .switcher button:hover { background: var(--bg-hover); }
  .switcher button.active { background: var(--bg-selected); color: var(--text); }
  .close { width: 28px; height: 28px; border: 0; border-radius: 50%; background: var(--control-bg); color: inherit; display: grid; place-items: center; cursor: default; flex: none; }
  .scroll { flex: 1; overflow: auto; }
  .clamp { max-width: 600px; margin: 0 auto; padding: 12px 12px 32px; display: flex; flex-direction: column; }
</style>
