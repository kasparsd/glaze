<script lang="ts">
  /** WinUI ProgressRing (Windows only): an indeterminate ring, as a busy indicator next to a line of text. */
  let { size = 20, label = 'Working' }: { size?: number; label?: string } = $props();
</script>

<span class="g-ring" style:width="{size}px" style:height="{size}px" role="progressbar" aria-label={label}>
  <svg viewBox="0 0 20 20" width={size} height={size} aria-hidden="true"><circle cx="10" cy="10" r="8" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-dasharray="26 100" /></svg>
</span>

<style>
  .g-ring { flex: none; display: inline-grid; color: var(--accent); }
  svg { animation: turn 1s linear infinite; }
  @keyframes turn { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { svg { animation: none; } }
</style>
