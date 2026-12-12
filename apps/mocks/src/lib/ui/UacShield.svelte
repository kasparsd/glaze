<script lang="ts">
  /** The UAC shield (blue and yellow quarters) that marks a button which makes Windows ask for permission (Windows only). */
  let { size = 16 }: { size?: number } = $props();
</script>

<svg class="g-shield" viewBox="0 0 16 16" width={size} height={size} aria-hidden="true">
  <path d="M8 .8 2 2.7v4.9c0 3.2 2.4 5.9 6 7.5 3.6-1.6 6-4.3 6-7.5V2.7Z" fill="#0f6cbd" />
  <path d="M8 .8V8H2V2.7Z" fill="#2b88d8" />
  <path d="M8 8h6c0 3.2-2.4 5.9-6 7.5Z" fill="#f5c518" />
  <path d="M2 8h6v7.5C4.4 13.9 2 11.2 2 8Z" fill="#f5c518" />
  <path d="M8 .8l6 1.9V8H8Z" fill="#2b88d8" />
  <path d="M8 .8 2 2.7v4.9c0 3.2 2.4 5.9 6 7.5 3.6-1.6 6-4.3 6-7.5V2.7Z" fill="none" stroke="rgba(0,0,0,.25)" stroke-width=".6" />
</svg>

<style>
  .g-shield { flex: none; display: block; }
</style>
