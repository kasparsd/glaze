<script lang="ts">
  // Placeholder mark: a glazed pane over a cloud. Not affiliated with Backblaze.
  let { size = 32, mono = false }: { size?: number; mono?: boolean } = $props();
  const id = `lg${Math.random().toString(36).slice(2, 7)}`;
</script>

<svg width={size} height={size} viewBox="0 0 32 32" aria-label="Glaze">
  {#if mono}
    <path d="M23.5 23H9.5a5.5 5.5 0 1 1 1-10.9A7 7 0 0 1 24 14a4.5 4.5 0 0 1-.5 9Z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" />
    <path d="M13 18.5l2.4 2.4 4.6-5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
  {:else}
    <defs>
      <linearGradient id={id} x1="0" y1="0" x2="1" y2="1">
        <stop offset="0" stop-color="#6ee7f9" /><stop offset=".55" stop-color="#3b82f6" /><stop offset="1" stop-color="#6d28d9" />
      </linearGradient>
    </defs>
    <rect width="32" height="32" rx="8" fill="url(#{id})" />
    <rect x="1" y="1" width="30" height="15" rx="7.5" fill="#fff" opacity=".18" />
    <path d="M23 22.5H10a5 5 0 1 1 .9-9.9A6.5 6.5 0 0 1 23.5 14a4.3 4.3 0 0 1-.5 8.5Z" fill="#fff" />
    <path d="M13.2 18l2.2 2.2 4.3-4.6" fill="none" stroke="#3b82f6" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
  {/if}
</svg>
