/**
 * Keeps the keyboard inside a mock's sheet or alert: focuses it on opening, keeps Tab inside
 * and gives focus back on closing. The native apps get this from their system dialogs.
 */
export function modal(node: HTMLElement) {
  const before = document.activeElement as HTMLElement | null;
  const focusables = () =>
    [...node.querySelectorAll<HTMLElement>('input, button, select, a[href], [tabindex="0"]')]
      .filter((e) => !(e as HTMLButtonElement).disabled && !e.closest('[inert]'));
  node.dataset.modal = '';
  if (!node.contains(document.activeElement)) {
    (node.querySelector<HTMLElement>('[data-focus]') ?? focusables()[0])?.focus({ preventScroll: true });
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Tab') return;
    const inside = node.contains(document.activeElement);
    // The gallery can show several mocks at once, so only claim stray focus when there is one dialog.
    if (!inside && !(document.activeElement === document.body && document.querySelectorAll('[data-modal]').length === 1)) return;
    const all = focusables();
    if (!all.length) return;
    const i = all.indexOf(document.activeElement as HTMLElement);
    const next = e.shiftKey ? (i <= 0 ? all.length - 1 : i - 1) : (i + 1) % all.length;
    e.preventDefault();
    all[next].focus();
  }
  window.addEventListener('keydown', onkeydown);
  return {
    destroy() {
      window.removeEventListener('keydown', onkeydown);
      if (before?.isConnected) before.focus({ preventScroll: true });
    },
  };
}
