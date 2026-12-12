<script lang="ts">
  /** WinUI InfoBar (Windows only): a coloured strip with a severity icon, a bold title, a message, an optional action button and a close ×. */
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  let { severity = 'warning', title, message, closable = false, onclose, action }: {
    severity?: 'informational' | 'success' | 'warning' | 'error'; title: string; message?: string;
    closable?: boolean; onclose?: () => void; action?: Snippet;
  } = $props();
  const glyph = $derived({ informational: 'i', success: 'check', warning: '!', error: 'x' }[severity]);
</script>

<div class="g-infobar {severity}" role={severity === 'error' || severity === 'warning' ? 'alert' : 'status'}>
  <span class="mark" aria-hidden="true">{#if glyph === 'check' || glyph === 'x'}<Icon name={glyph} size={10} />{:else}{glyph}{/if}</span>
  <span class="text"><strong>{title}</strong>{#if message}<span class="msg">{message}</span>{/if}</span>
  {#if action}<span class="act">{@render action()}</span>{/if}
  {#if closable}<button class="close" aria-label="Close" onclick={onclose}><Icon name="x" size={14} /></button>{/if}
</div>

<style>
  .g-infobar {
    --ib: #f6f6f6; --ib-fg: var(--accent);
    display: flex; align-items: center; gap: 12px; min-height: 48px; padding: 8px 12px 8px 16px; box-sizing: border-box;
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
  .act { flex: none; display: flex; }
  .close { flex: none; display: grid; place-items: center; width: 32px; height: 32px; border: 0; border-radius: 4px; background: none; color: var(--text); cursor: default; }
  .close:hover { background: var(--bg-hover); }
</style>
