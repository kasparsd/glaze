<script lang="ts">
  /** A Windows 11 toast with a button, bottom-right above the taskbar. */
  import { Icon, Logo } from '../../ui';
  import type { Status } from '../../model/status';

  let { status, shifted = false, onopen, ondismiss }: {
    status: Status; shifted?: boolean; onopen: () => void; ondismiss: () => void;
  } = $props();
</script>

<div class="toast" class:shifted role="alert">
  <header>
    <Logo size={16} /><span>Glaze</span>
    <span class="sp"></span>
    <button aria-label="Dismiss" onclick={ondismiss}><Icon name="x" size={12} /></button>
  </header>
  <strong>{status.headline}</strong>
  <p>{status.detail}</p>
  <div class="btns">
    <button class="act" onclick={onopen}>Open Glaze</button>
    <button class="act" onclick={ondismiss}>Dismiss</button>
  </div>
</div>

<style>
  .toast {
    position: absolute; right: 12px; bottom: 60px; width: 364px; z-index: 6; padding: 12px 14px 14px;
    border-radius: 8px; background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: var(--shadow-pop);
    border: 1px solid var(--separator); color: var(--text); display: flex; flex-direction: column; gap: 4px;
  }
  .toast.shifted { right: 384px; }
  header { display: flex; align-items: center; gap: 8px; font-size: 12px; color: var(--text-2); margin-bottom: 4px; }
  .sp { flex: 1; }
  header button { display: grid; place-items: center; width: 22px; height: 22px; border: 0; border-radius: 4px; background: none; color: inherit; }
  header button:hover { background: var(--bg-hover); }
  strong { font-weight: 600; }
  p { margin: 0; color: var(--text-2); font-size: var(--fs-small); }
  .btns { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; margin-top: 10px; }
  .act { height: 32px; border-radius: 4px; border: 1px solid var(--control-border); border-bottom-color: rgba(0,0,0,.16); background: var(--control-bg); color: var(--text); cursor: default; }
  .act:hover { filter: brightness(.97); }
</style>
