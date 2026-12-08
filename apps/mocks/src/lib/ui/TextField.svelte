<script lang="ts">
  import type { HTMLInputAttributes } from 'svelte/elements';
  import Icon from './Icon.svelte';
  let {
    value = $bindable(''), placeholder = '', type = 'text', icon, label, name, autocomplete, inputmode, maxlength,
    invalid = false, disabled = false, hint, oninput,
  }: {
    value?: string; placeholder?: string; type?: string; icon?: string; label?: string;
    /** Form hooks so password managers and one-time-code AutoFill recognise the field. */
    name?: string; autocomplete?: HTMLInputAttributes['autocomplete']; inputmode?: 'text' | 'numeric' | 'email' | 'url'; maxlength?: number;
    invalid?: boolean; disabled?: boolean; hint?: string; oninput?: () => void;
  } = $props();
</script>

<label class="g-field">
  {#if label}<span class="label">{label}</span>{/if}
  <span class="wrap" class:invalid>
    {#if icon}<Icon name={icon} size={14} />{/if}
    <input {type} {placeholder} {name} {autocomplete} {inputmode} {maxlength} {disabled} {oninput} aria-invalid={invalid || undefined} autocapitalize="none" autocorrect="off" spellcheck="false" bind:value />
  </span>
  {#if hint}<span class="hint">{hint}</span>{/if}
</label>

<style>
  .g-field { display: flex; flex-direction: column; gap: 5px; }
  .label { font-size: var(--fs-small); color: var(--text-2); font-weight: 500; }
  .wrap {
    display: flex; align-items: center; gap: 6px; min-height: var(--control-h); padding: 0 9px;
    border-radius: var(--r-sm); background: var(--control-bg); border: 1px solid var(--control-border); color: var(--text-2);
  }
  .hint { font-size: var(--fs-small); color: var(--text-2); }
  .wrap.invalid { border-color: var(--error); }
  input:disabled { opacity: .55; }
  .wrap:focus-within { outline: 3px solid var(--accent-soft); border-color: var(--accent); }
  input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; color: var(--text); }
  input::placeholder { color: var(--text-3); }
  :global(.p-windows) .wrap { border-bottom: 1px solid var(--text-3); }
  :global(.p-windows) .wrap:focus-within { outline: none; border-bottom: 2px solid var(--accent); }
  :global(.p-linux) .wrap { border: 0; }
  :global(.p-ios) .wrap { border: 0; border-radius: 10px; min-height: 36px; }
</style>
