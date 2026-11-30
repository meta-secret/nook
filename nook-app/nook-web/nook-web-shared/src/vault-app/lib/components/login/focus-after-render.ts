import { tick } from "svelte";

/** Move focus after a navigation action has mounted its destination. */
export async function focusAfterRender(id: string): Promise<void> {
  await tick();
  document.getElementById(id)?.focus();
}

/** Orient a keyboard or screen-reader user when navigation removed the
 * previous control. Preserve focus if a protection control claimed it. */
export function focusHeadingOnEntry(heading: HTMLElement): void {
  if (document.activeElement === document.body) heading.focus();
}
