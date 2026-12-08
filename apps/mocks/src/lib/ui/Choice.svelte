<script lang="ts" generics="T extends string">
  /**
   * "Pick one of a few": a segmented control on Apple platforms, a ComboBox on
   * Windows (Fluent settings cards) and a combo row on GNOME. Segmented
   * controls mean "switch view" on Windows and are linked buttons on GNOME.
   */
  import { usePlatform } from '../model/platform';
  import Segmented from './Segmented.svelte';
  import Select from './Select.svelte';

  let { value, options, onchange }: { value: T; options: { value: T; label: string }[]; onchange?: (v: T) => void } = $props();
  const p = usePlatform();
</script>

{#if p === 'macos' || p === 'ios'}
  <Segmented {value} {options} {onchange} />
{:else}
  <Select {value} {options} {onchange} />
{/if}
