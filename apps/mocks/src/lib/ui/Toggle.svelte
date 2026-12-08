<script lang="ts">
  import { usePlatform } from '../model/platform';
  let { checked = false, onchange, label }: { checked?: boolean; onchange?: (v: boolean) => void; label?: string } = $props();
  const platform = usePlatform();
</script>

<button class="g-toggle" role="switch" aria-checked={checked} aria-label={label} onclick={() => onchange?.(!checked)}>
  {#if platform === 'windows'}<span class="state">{checked ? 'On' : 'Off'}</span>{/if}
  <span class="track" class:on={checked}><span class="thumb"></span></span>
</button>

<style>
  .g-toggle { display: inline-flex; align-items: center; gap: 10px; background: none; border: 0; padding: 0; cursor: default; }
  .track {
    position: relative; width: var(--switch-w); height: var(--switch-h); border-radius: 999px;
    background: var(--control-bg); box-shadow: inset 0 0 0 1px var(--control-border); transition: background .15s;
  }
  :global(.p-macos) .track, :global(.p-ios) .track { background: rgba(120,120,128,.24); box-shadow: none; }
  :global(.p-linux) .track { background: rgba(0,0,6,.15); box-shadow: none; }
  :global(.p-linux.dark) .track { background: rgba(255,255,255,.18); }
  .thumb {
    position: absolute; top: 2px; left: 2px; width: calc(var(--switch-h) - 4px); height: calc(var(--switch-h) - 4px);
    border-radius: 50%; background: #fff; box-shadow: 0 1px 2px rgba(0,0,0,.25); transition: transform .15s;
  }
  .on { background: var(--accent) !important; box-shadow: none; }
  .on .thumb { transform: translateX(calc(var(--switch-w) - var(--switch-h))); }
  :global(.p-ios) .on { background: var(--ok) !important; }
  :global(.p-windows) .track { box-shadow: inset 0 0 0 1px var(--text-2); background: transparent; }
  :global(.p-windows) .thumb { background: var(--text-2); box-shadow: none; width: 12px; height: 12px; top: 4px; left: 4px; }
  :global(.p-windows) .on .thumb { background: var(--accent-text); transform: translateX(20px); }
  .state { font-size: var(--fs); color: var(--text); min-width: 22px; text-align: right; }
</style>
