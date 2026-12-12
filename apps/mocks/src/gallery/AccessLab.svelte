<script lang="ts">
  /**
   * Full Disk Access lab: the ways to guide someone through granting Full Disk
   * Access, side by side on one simulated Mac. Glaze’s step on the left, a stand-in for System Settings
   * on the right, and (options C and D) the drag helper under it. Findings and sources:
   * docs/notes/2026-12-12-full-disk-access-onboarding.md.
   */
  import Frame from './Frame.svelte';
  import { AppIcon } from '../lib/ui';
  import MacDesktop from '../lib/shells/macos/MacDesktop.svelte';
  import MacPrivacySettings from '../lib/shells/macos/MacPrivacySettings.svelte';
  import AccessStep from '../lib/screens/access/AccessStep.svelte';
  import AccessHelper from '../lib/screens/access/AccessHelper.svelte';
  import { providePlatform } from '../lib/model/platform';
  import { status } from '../lib/model/status';
  import { access, accessContexts, accessOptions, osFlows, type AccessOption } from '../lib/model/access.svelte';
  import { accessFindings } from './accessNotes';

  let { dark = false }: { dark?: boolean } = $props();
  providePlatform('macos');

  const W = 1180, H = 760;
  const s = $derived(status('macos'));
  const current = $derived(accessOptions.find((o) => o.id === access.option)!);
  const findings = $derived(accessFindings[access.option]);

  function pick(o: AccessOption) { access.option = o; access.reset(); }
  $effect(() => { void access.context; void access.preListed; void access.os; access.reset(); });
</script>

<div class="lab">
  <div class="controls">
    <div class="opts" role="radiogroup" aria-label="Option">
      {#each accessOptions as o (o.id)}
        <button role="radio" aria-checked={access.option === o.id} class:on={access.option === o.id} onclick={() => pick(o.id)}>{o.label}</button>
      {/each}
    </div>
    <label>
      <span>When</span>
      <select bind:value={access.context}>
        {#each accessContexts as c (c.id)}<option value={c.id}>{c.label}</option>{/each}
      </select>
    </label>
    <div class="opts" role="radiogroup" aria-label="System Settings flow">
      {#each osFlows as f (f.id)}
        <button role="radio" aria-checked={access.os === f.id} class:on={access.os === f.id} onclick={() => (access.os = f.id)}>{f.label}</button>
      {/each}
    </div>
    <label class="check" class:off={access.newFlow}><input type="checkbox" bind:checked={access.preListed} disabled={access.newFlow} /> Glaze already in the list</label>
    <button class="reset" onclick={() => access.reset()}>Start over</button>
  </div>

  <div class="body">
    <div class="stage" style:aspect-ratio="{W} / {H}">
      <Frame width={W} height={H}>
        <div class="p-root p-macos mock" class:dark>
          <MacDesktop status={s}>
            <div class="desk">
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="w glaze" class:top={access.front === 'glaze'} onclick={() => (access.front = 'glaze')}>
                <AccessStep onclose={() => access.reset()} />
              </div>
              {#if access.settingsOpen}
                <div class="w settings" class:top={access.front === 'settings'}>
                  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                  <div onclick={() => (access.front = 'settings')}><MacPrivacySettings onclose={() => access.closeSettings()} /></div>
                </div>
                {#if access.helper}<div class="w helper"><AccessHelper /></div>{/if}
              {/if}
              {#if access.option === 'guided' && access.detected !== 'none' && access.front === 'settings' && access.settingsOpen}
                <!-- A user notification (UserNotifications), not a custom toast: macOS won't let Glaze take focus
                     from System Settings, and shouldn't. Clicking it brings the Glaze window forward. -->
                <button class="w note" onclick={() => access.returnToGlaze()}>
                  <AppIcon size={30} />
                  <span><strong>Glaze</strong>{access.detected === 'full' ? 'Glaze can read all your files now.' : 'Glaze can read some of your files. Click to see what’s missing.'}</span>
                </button>
              {/if}
            </div>
          </MacDesktop>
        </div>
      </Frame>
    </div>

    <aside class="side">
      {#if access.option === 'guided'}<span class="tag implemented">Implemented</span>{:else}<span class="tag future">Future</span>{/if}
      <h3>{current.label}</h3>
      <p>{current.blurb}</p>
      <h4>Try it</h4>
      <ol>{#each findings.tryIt as t, i (i)}<li>{t}</li>{/each}</ol>
      <h4>Good</h4>
      <ul>{#each findings.pros as t, i (i)}<li>{t}</li>{/each}</ul>
      <h4>Watch out</h4>
      <ul>{#each findings.cons as t, i (i)}<li>{t}</li>{/each}</ul>
      {#if findings.seenIn.length}
        <h4>Seen in</h4>
        <ul>{#each findings.seenIn as t, i (i)}<li>{t}</li>{/each}</ul>
      {/if}
    </aside>
  </div>
</div>

<style>
  .lab { display: flex; flex-direction: column; gap: 12px; padding: 0 20px 20px; }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 14px; font-size: 13px; }
  .opts { display: flex; border-radius: 8px; overflow: hidden; box-shadow: 0 0 0 1px var(--g-border, rgba(127,127,127,.35)); }
  .opts button { border: 0; padding: 6px 12px; background: none; color: inherit; font: inherit; cursor: pointer; }
  .opts button + button { border-left: 1px solid rgba(127,127,127,.35); }
  .opts button.on { background: #0a84ff; color: #fff; }
  .controls label { display: flex; align-items: center; gap: 6px; }
  .controls label.off { opacity: .45; }
  .reset { padding: 5px 12px; border-radius: 6px; border: 1px solid rgba(127,127,127,.35); background: none; color: inherit; font: inherit; cursor: pointer; }
  .body { display: grid; grid-template-columns: minmax(0, 1fr) 320px; gap: 16px; align-items: start; }
  .stage { width: 100%; border-radius: 12px; overflow: hidden; }
  .mock { width: 100%; height: 100%; }
  .desk { position: absolute; inset: 0; }
  .w { position: absolute; z-index: 1; }
  .w.top { z-index: 2; }
  .glaze { left: 30px; top: 30px; }
  .settings { left: 460px; top: 56px; }
  .helper { left: 650px; top: 610px; z-index: 3; }
  .note { right: 12px; top: 8px; z-index: 4; width: 340px; display: flex; align-items: center; gap: 10px; padding: 10px 12px; border: 0; border-radius: 18px; background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: var(--shadow-pop); color: var(--text); font: 13px var(--font); text-align: left; animation: slide .3s ease-out; }
  .note span { display: flex; flex-direction: column; }
  @keyframes slide { from { translate: 24px 0; opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .note { animation: none; } }
  .side { font-size: 13px; line-height: 1.45; }
  .side h3 { margin: 8px 0 4px; font-size: 15px; }
  .side h4 { margin: 14px 0 4px; font-size: 12px; text-transform: uppercase; letter-spacing: .04em; opacity: .7; }
  .side p { margin: 0; }
  .side ul, .side ol { margin: 0; padding-left: 18px; }
  .side li + li { margin-top: 4px; }
  @media (max-width: 1100px) { .body { grid-template-columns: 1fr; } }
</style>
