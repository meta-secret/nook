import { tick } from "svelte";

/** Move focus after a navigation action has mounted its destination. */
export async function focusAfterRender(id: string): Promise<void> {
  await tick();
  document.getElementById(id)?.focus();
}
