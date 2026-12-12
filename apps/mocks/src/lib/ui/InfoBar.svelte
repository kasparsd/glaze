<script lang="ts">
  /** WinUI InfoBar (Windows only): a coloured strip with a severity icon, a bold title, a message, an optional action button and a close ×. */
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  let { severity = 'warning', title, message, closable = false, onclose, action, below, stacked = false, progress }: {
    severity?: 'informational' | 'success' | 'warning' | 'error'; title?: string; message?: string;
    closable?: boolean; onclose?: () => void; action?: Snippet;
    /** Content under the action button (WinUI `InfoBar.Content`, here the quiet second choice): the long-message layout. */
    below?: Snippet;
    /** Title above the message and the action under both, as WinUI wraps a long message. */
    stacked?: boolean;
    /** A ProgressBar along the bottom edge: 0..100, or null while the size is unknown. */
    progress?: number | null;
  } = $props();
  const glyph = $derived({ informational: 'i', success: 'check', warning: '!', error: 'x' }[severity]);
</script>

<div class="g-infobar {severity}" class:stacked class:has-progress={progress !== undefined} role={severity === 'error' || severity === 'warning' ? 'alert' : 'status'}>
  <span class="mark" aria-hidden="true">{#if glyph === 'check' || glyph === 'x'}<Icon name={glyph} size={10} />{:else}{glyph}{/if}</span>
  {#if stacked}
    <span class="body">
      <span class="text">{#if title}<strong>{title}</strong>{/if}{#if message}<span class="msg" class:alone={!title}>{message}</span>{/if}</span>
      {#if action}<span class="act">{@render action()}</span>{/if}
      {#if below}<span class="below">{@render below()}</span>{/if}
    </span>
  {:else}
    <span class="text">{#if title}<strong>{title}</strong>{/if}{#if message}<span class="msg" class:alone={!title}>{message}</span>{/if}</span>
    {#if action}<span class="act">{@render action()}</span>{/if}
  {/if}
  {#if closable}<button class="close" aria-label="Close" onclick={onclose}><Icon name="x" size={14} /></button>{/if}
  {#if progress !== undefined}
    <span class="track" role="progressbar" aria-valuenow={progress ?? undefined}><span class="fill" class:indeterminate={progress === null} style:width={progress === null ? '30%' : `${progress}%`}></span></span>
  {/if}
</div>

<style>
  .g-infobar {
    --ib: #f6f6f6; --ib-fg: var(--accent);
    position: relative; display: flex; align-items: center; gap: 12px; min-height: 48px; padding: 8px 12px 8px 16px; box-sizing: border-box;
    border-radius: 4px; background: var(--ib); box-shadow: inset 0 0 0 1px var(--border); color: var(--text); font-size: 14px;
  }
  .warning { --ib: #fff4ce; --ib-fg: #9d5d00; }
  .error { --ib: #fde7e9; --ib-fg: #c42b1c; }
  .success { --ib: #dff6dd; --ib-fg: #0f7b0f; }
  :global(.p-windows.dark) .g-infobar { --ib: #2f2f2f; --ib-fg: #60cdff; }
  :global(.p-windows.dark) .warning { --ib: #433519; --ib-fg: #fce100; }
  :global(.p-windows.dark) .error { --ib: #442726; --ib-fg: #ff99a4; }
  :global(.p-windows.dark) .success { --ib: #393d1b; --ib-fg: #6ccb5f; }
  .mark {
    flex: none; display: grid; place-items: center; width: 16px; height: 16px; border-radius: 50%;
    background: var(--ib-fg); color: var(--ib); font-size: 11px; font-weight: 700; --icon-stroke: 3;
  }
  .text { flex: 1; min-width: 0; line-height: 20px; }
  strong { font-weight: 600; }
  .msg { color: var(--text); margin-left: 6px; }
  .msg.alone { margin-left: 0; }
  .act { flex: none; display: flex; }
  .close { flex: none; display: grid; place-items: center; width: 32px; height: 32px; border: 0; border-radius: 4px; background: none; color: var(--text); cursor: default; }
  .close:hover { background: var(--bg-hover); }

  /* Long message: the title, the message under it, the content, then the action button. The mark stays at the top. */
  .stacked { align-items: flex-start; padding-top: 14px; padding-bottom: 14px; }
  .stacked .mark { margin-top: 2px; }
  .stacked .close { margin: -6px 0 0; }
  .body { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px; }
  .stacked .text { flex: none; }
  .stacked strong { display: block; }
  .stacked .msg { display: block; margin: 2px 0 0; }
  .stacked .act { align-self: flex-start; margin-top: 4px; }
  .below { display: flex; flex-direction: column; align-items: flex-start; gap: 4px; }

  /* A progress bar along the bottom edge of the bar. */
  .has-progress { padding-bottom: 12px; overflow: hidden; }
  .track { position: absolute; left: 0; right: 0; bottom: 0; height: 3px; background: var(--text-3); }
  .fill { display: block; height: 100%; background: var(--accent); }
  .indeterminate { animation: slide 1.4s ease-in-out infinite; }
  @keyframes slide { from { transform: translateX(-100%); } to { transform: translateX(340%); } }
</style>
