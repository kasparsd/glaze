<script lang="ts">
  /** A health state as a shape (and a label for VoiceOver), so colour is never the only signal. */
  import { Icon } from '../../ui';
  import type { Computer } from '../../model/types';
  import { glyphFor, healthLabel, toneFor } from './computers';
  let { health, size = 18 }: { health: Computer['health']; size?: number } = $props();
</script>

<span class="glyph tone-{toneFor(health)}" role="img" aria-label={healthLabel(health)}><Icon name={glyphFor(health)} {size} /></span>

<style>
  .glyph { display: inline-grid; place-items: center; color: var(--tone); }
</style>
