<script lang="ts">
  /** GNOME 48 Quick Settings with the Background Apps section. */
  import { Icon, Logo } from '../../ui';
  import type { Status } from '../../model/status';

  let { status, onopen }: { status: Status; onopen: () => void } = $props();
  /** The line Glaze hands the Background portal via SetStatus. */
  const line = $derived(status.progress !== null ? `${status.headline} · ${Math.round(status.progress)}%` : status.headline);
  const tiles = [
    { icon: 'wifi', title: 'Home Wi-Fi', sub: 'Connected', on: true },
    { icon: 'bell', title: 'Do not disturb', sub: '', on: false },
    { icon: 'gauge', title: 'Balanced', sub: 'Power mode', on: true },
    { icon: 'eye-off', title: 'Night light', sub: 'On until sunrise', on: false },
  ];
</script>

<div class="qs">
  <div class="top">
    <span class="search"><Icon name="battery" size={14} />87%</span>
    <span class="spacer"></span>
    <span class="round"><Icon name="settings" size={15} /></span>
    <span class="round"><Icon name="lock" size={15} /></span>
    <span class="round"><Icon name="power" size={15} /></span>
  </div>
  <div class="slider"><Icon name="music" size={15} /><span class="track"><i style="width:62%"></i></span></div>
  <div class="tiles">
    {#each tiles as t (t.title)}
      <div class="tile" class:on={t.on}>
        <Icon name={t.icon} size={16} />
        <span class="tt"><strong>{t.title}</strong>{#if t.sub}<small>{t.sub}</small>{/if}</span>
      </div>
    {/each}
  </div>
  <div class="bg">
    <h4>Background apps</h4>
    <button class="app" onclick={onopen}>
      <span class="ic"><Logo size={28} /></span>
      <span class="tt"><strong>Glaze</strong><small>{line}</small></span>
      <Icon name="chevron-right" size={14} />
    </button>
  </div>
</div>

<style>
  .qs { display: flex; flex-direction: column; gap: 10px; padding: 12px; border-radius: 24px; background: #242428; color: #fff; box-shadow: 0 4px 24px rgba(0,0,0,.45), 0 0 0 1px rgba(255,255,255,.08); font-size: 14px; }
  .top { display: flex; align-items: center; gap: 6px; }
  .search { display: inline-flex; align-items: center; gap: 6px; height: 34px; padding: 0 12px; border-radius: 99px; background: rgba(255,255,255,.1); font-weight: 700; }
  .spacer { flex: 1; }
  .round { width: 34px; height: 34px; border-radius: 50%; background: rgba(255,255,255,.1); display: grid; place-items: center; }
  .slider { display: flex; align-items: center; gap: 10px; padding: 0 6px; height: 28px; }
  .track { flex: 1; height: 8px; border-radius: 4px; background: rgba(255,255,255,.14); overflow: hidden; }
  .track i { display: block; height: 100%; background: #78aeed; border-radius: 4px; }
  .tiles { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
  .tile { display: flex; align-items: center; gap: 10px; min-height: 46px; padding: 0 12px; border-radius: 99px; background: rgba(255,255,255,.1); }
  .tile.on { background: #3584e4; }
  .tt { display: flex; flex-direction: column; min-width: 0; line-height: 1.2; text-align: left; }
  .tt strong { font-weight: 700; font-size: 13.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tt small { font-size: 12px; opacity: .72; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .bg { display: flex; flex-direction: column; gap: 6px; padding-top: 4px; }
  h4 { margin: 0; padding: 0 6px; font-size: 12px; font-weight: 700; opacity: .7; }
  .app { display: flex; align-items: center; gap: 12px; padding: 8px 12px 8px 8px; border: 0; border-radius: 16px; background: rgba(255,255,255,.1); color: inherit; text-align: left; cursor: default; }
  .app:hover { background: rgba(255,255,255,.16); }
  .app .tt { flex: 1; }
  .ic { width: 36px; height: 36px; border-radius: 10px; background: rgba(255,255,255,.1); display: grid; place-items: center; overflow: hidden; }
</style>
