<script lang="ts">
  /** GNOME notification banner with actions, as Glaze posts it when something needs attention. */
  import { Logo } from '../../ui';
  import type { Status } from '../../model/status';

  let { status, onopen, ondismiss }: { status: Status; onopen: () => void; ondismiss: () => void } = $props();
</script>

<div class="banner" role="alert">
  <div class="head">
    <span class="ic"><Logo size={22} /></span>
    <div class="txt">
      <strong>{status.headline}</strong>
      <span>{status.detail}</span>
    </div>
    <span class="app">Glaze · now</span>
  </div>
  <div class="btns">
    <button onclick={onopen}>Open</button>
    <button onclick={ondismiss}>Dismiss</button>
  </div>
</div>

<style>
  .banner { width: 400px; padding: 10px; border-radius: 20px; background: #2b2b30; color: #fff; box-shadow: 0 4px 24px rgba(0,0,0,.45), 0 0 0 1px rgba(255,255,255,.08); display: flex; flex-direction: column; gap: 10px; font-size: 14px; }
  .head { display: flex; gap: 10px; align-items: flex-start; }
  .ic { width: 40px; height: 40px; border-radius: 10px; background: rgba(255,255,255,.1); display: grid; place-items: center; flex: none; overflow: hidden; }
  .txt { flex: 1; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .txt strong { font-weight: 700; }
  .txt span { font-size: 13px; opacity: .8; }
  .app { font-size: 11.5px; opacity: .6; white-space: nowrap; }
  .btns { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  button { height: 34px; border: 0; border-radius: 99px; background: rgba(255,255,255,.12); color: inherit; font-weight: 700; cursor: default; }
  button:hover { background: rgba(255,255,255,.2); }
</style>
