<script lang="ts">
  let { value = null, tone = 'busy' }: { value?: number | null; tone?: string } = $props();
</script>

<div class="g-progress tone-{tone}" class:indeterminate={value === null} role="progressbar" aria-valuenow={value ?? undefined}>
  <div class="fill" style:width={value === null ? '30%' : `${value}%`}></div>
</div>

<style>
  .g-progress { height: 6px; border-radius: 99px; background: var(--bg-selected); overflow: hidden; }
  .fill { height: 100%; border-radius: inherit; background: var(--tone, var(--accent)); transition: width .6s ease; }
  .indeterminate .fill { animation: slide 1.4s ease-in-out infinite; }
  @keyframes slide { from { transform: translateX(-100%); } to { transform: translateX(340%); } }
  :global(.p-windows) .g-progress { height: 3px; background: var(--text-3); }
  :global(.p-ios) .g-progress { height: 4px; }
  :global(.p-macos) .g-progress { height: 5px; }
</style>
