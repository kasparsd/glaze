<script lang="ts">
  /**
   * The drag helper (Future, design only): a small floating panel that sits under System Settings with
   * Glaze’s icon in it. Dragging the icon into the Full Disk Access list adds Glaze, the same as + and
   * the open panel. In the app: an `NSPanel` (utility, non-activating, floating level) whose content is
   * a SwiftUI view, and the icon an `.onDrag` item provider for Glaze.app’s file URL, which is the drag
   * Finder itself makes. HIG: Panels; it is custom only in where it sits. It never covers the list and
   * closes itself once Glaze is added. Drag has no keyboard path, so the panel names the + alternative.
   */
  import { AppIcon, Icon } from '../../ui';
  import { access } from '../../model/access.svelte';

  let dragging = $state(false);
  function start(e: DragEvent) {
    e.dataTransfer?.setData('application/x-glaze-app', 'file:///Applications/Glaze.app');
    e.dataTransfer?.setData('text/uri-list', 'file:///Applications/Glaze.app');
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy';
    dragging = true;
  }
  function end() { dragging = false; access.dropping = false; }
</script>

<div class="panel" role="dialog" aria-label="Add Glaze to Full Disk Access">
  <div class="bar">
    <button class="close" aria-label="Close" onclick={() => (access.helper = false)}></button>
    <span>Glaze</span>
  </div>
  <div class="body">
    <span class="arrow" aria-hidden="true"><Icon name="chevron-left" size={14} /></span>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="drag" class:dragging draggable="true" ondragstart={start} ondragend={end} title="Drag Glaze into the list" aria-label="Glaze app. Drag into the Full Disk Access list.">
      <AppIcon size={44} />
      <span>Glaze</span>
    </div>
    <div class="text">
      <strong>Drag Glaze into the list</strong>
      <small>Or click + under the list and choose Glaze in Applications.</small>
    </div>
  </div>
</div>

<style>
  .panel { width: 320px; border-radius: 16px; background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: var(--shadow-pop); color: var(--text); font-size: 13px; animation: in .25s ease-out; }
  @keyframes in { from { opacity: 0; translate: 0 -6px; } }
  @media (prefers-reduced-motion: reduce) { .panel { animation: none; } }
  .bar { position: relative; display: flex; align-items: center; padding: 8px 10px 0; }
  .bar span { position: absolute; left: 0; right: 0; text-align: center; font-size: 11px; font-weight: 600; color: var(--text-2); pointer-events: none; }
  .close { width: 10px; height: 10px; padding: 0; border: 0; border-radius: 50%; background: #ff5f57; }
  .body { display: flex; align-items: center; gap: 12px; padding: 8px 16px 14px; }
  .arrow { display: grid; place-items: center; color: var(--accent); transform: rotate(90deg); }
  .drag { display: flex; flex-direction: column; align-items: center; gap: 2px; padding: 4px; border-radius: 10px; cursor: grab; font-size: 11px; }
  .drag:hover { background: var(--bg-hover); }
  .drag.dragging { opacity: .4; }
  .text { display: flex; flex-direction: column; gap: 2px; }
  .text small { font-size: 11px; color: var(--text-2); }
</style>
