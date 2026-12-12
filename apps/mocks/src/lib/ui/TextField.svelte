<script lang="ts">
  import Icon from './Icon.svelte';
  let {
    value = $bindable(''), placeholder = '', type = 'text', icon, label, rows, invalid = false,
  }: { value?: string; placeholder?: string; type?: string; icon?: string; label?: string; rows?: number; invalid?: boolean } = $props();
</script>

<label class="g-field">
  {#if label}<span class="label">{label}</span>{/if}
  <span class="wrap" class:invalid class:multi={!!rows}>
    {#if icon}<Icon name={icon} size={14} />{/if}
    {#if rows}<textarea {rows} {placeholder} aria-invalid={invalid} bind:value></textarea>
    {:else}<input {type} {placeholder} bind:value />{/if}
  </span>
</label>

<style>
  .g-field { display: flex; flex-direction: column; gap: 5px; }
  .label { font-size: var(--fs-small); color: var(--text-2); font-weight: 500; }
  .wrap {
    display: flex; align-items: center; gap: 6px; min-height: var(--control-h); padding: 0 9px;
    border-radius: var(--r-sm); background: var(--control-bg); border: 1px solid var(--control-border); color: var(--text-2);
  }
  .wrap:focus-within { outline: 3px solid var(--accent-soft); border-color: var(--accent); }
  .wrap.multi { padding: 6px 9px; align-items: flex-start; }
  .wrap.invalid { border-color: var(--error); }
  textarea { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; color: var(--text); font: inherit; resize: none; }
  textarea::placeholder { color: var(--text-3); }
  input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; color: var(--text); }
  input::placeholder { color: var(--text-3); }
  :global(.p-windows) .wrap { border-bottom: 1px solid var(--text-3); }
  :global(.p-windows) .wrap:focus-within { outline: none; border-bottom: 2px solid var(--accent); }
  :global(.p-linux) .wrap { border: 0; }
  :global(.p-ios) .wrap { border: 0; border-radius: 10px; min-height: 36px; }
</style>
