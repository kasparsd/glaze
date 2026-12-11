<script lang="ts">
  /** The iOS "glance": a home screen widget answering "are my computers protected?" */
  import { AppIcon, Icon } from '../../ui';
  import { store } from '../../model/store.svelte';
  import * as f from '../../model/format';
  import { accountComputers, healthLabel, isAttention, osIcon, toneFor } from './computers';
  import { symbols } from '../../model/contract';

  let { onopen }: { onopen?: () => void } = $props();
  const computers = $derived(accountComputers());
  const worst = $derived(computers.find((c) => isAttention(c.health)) ?? null);
  const apps = ['#ff9f0a', '#34c759', '#5e5ce6', '#ff375f', '#64d2ff', '#ffd60a', '#bf5af2', '#30b0c7'];
</script>

<div class="home">
  <button class="widget" onclick={onopen}>
    <div class="wtop">
      <AppIcon size={22} />
      <strong>Glaze</strong>
      {#if worst}<span class="warn"><Icon name="alert-triangle" size={13} /> 1 issue</span>{/if}
    </div>
    {#if store.signedIn}
      <ul>
        {#each computers.slice(0, 3) as c (c.id)}
          <li class="tone-{toneFor(c.health)}">
            <Icon name={osIcon(c)} size={16} />
            <span class="name">{c.name}</span>
            <!-- A shape as well as a colour (HIG: Accessibility). -->
            <span class="state" aria-label={healthLabel(c.health)}><Icon name={symbols[c.health]} size={14} /></span>
            <span class="when">{c.health === 'backing-up' || c.health === 'seeding' ? healthLabel(c.health) : f.ago(c.lastBackup, store.now)}</span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="out">Sign in to see your computers.</p>
    {/if}
  </button>
  <div class="grid">
    {#each apps as color, i (i)}<span class="app" style:background={color}></span>{/each}
    <button class="app glaze" onclick={onopen} aria-label="Open Glaze"><AppIcon size={62} /></button>
  </div>
  <div class="dock">{#each apps.slice(0, 4) as color, i (i)}<span class="app" style:background={color}></span>{/each}</div>
</div>

<style>
  .home { position: absolute; inset: 0; padding: 70px 24px 0; background: linear-gradient(170deg, #f5a37a 0%, #d16ba5 40%, #5a63c9 75%, #23317d 100%); color: #fff; }
  :global(.p-ios.dark) .home { background: linear-gradient(170deg, #5c2a46 0%, #2c2a6b 50%, #090b22 100%); }
  .widget { width: 100%; text-align: left; padding: 16px; border-radius: 22px; border: 0; background: var(--popover-bg); backdrop-filter: var(--blur); color: var(--text); display: flex; flex-direction: column; gap: 10px; box-shadow: 0 4px 20px rgba(0,0,0,.12); }
  .wtop { display: flex; align-items: center; gap: 8px; font-size: 15px; }
  .warn { margin-left: auto; display: flex; gap: 4px; align-items: center; color: var(--warn); font-size: 13px; font-weight: 600; }
  ul { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  li { display: flex; align-items: center; gap: 8px; font-size: 14px; }
  li :global(.g-icon) { color: var(--text-2); }
  .name { flex: 1; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .state { display: flex; }
  .state :global(.g-icon) { color: var(--tone); }
  .when { color: var(--text-2); font-size: 13px; min-width: 86px; text-align: right; }
  .out { margin: 0; color: var(--text-2); font-size: 14px; }
  .grid { display: grid; grid-template-columns: repeat(4, 62px); justify-content: space-between; row-gap: 30px; margin-top: 30px; }
  .app { width: 62px; height: 62px; border-radius: 15px; opacity: .85; border: 0; padding: 0; display: block; }
  .glaze { opacity: 1; background: none; overflow: hidden; }
  .dock { position: absolute; left: 14px; right: 14px; bottom: 22px; height: 94px; border-radius: 34px; background: rgba(255,255,255,.25); backdrop-filter: blur(20px); display: flex; justify-content: space-around; align-items: center; }
</style>
