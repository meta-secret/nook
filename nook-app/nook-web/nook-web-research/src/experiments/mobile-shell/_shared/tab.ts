import type { LucideIcon } from '@lucide/svelte'
import type { Screen } from './model'
import type { Shell } from './shell.svelte'

/** One bottom tab: the root screen it shows, its label and icon, and when it
 * carries an attention mark, such as data kept only in this browser. */
export type Tab = {
  readonly screen: Screen
  readonly label: string
  readonly icon: LucideIcon
  readonly attention: (shell: Shell) => boolean
}
