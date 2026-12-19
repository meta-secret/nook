<!-- A 44 px square header action with an accessible name. An attention mark
flags a state the user should look at, such as data kept only here. -->
<script lang="ts">
  import type { LucideIcon } from '@lucide/svelte'
  import { mobile } from './mobile-ui'

  let {
    icon: Icon,
    label,
    testid,
    attention = false,
    onclick,
  }: {
    icon: LucideIcon
    label: string
    testid: string
    attention?: boolean
    onclick: () => void
  } = $props()
</script>

<button
  type="button"
  class={mobile.icon}
  aria-label={label}
  data-testid={testid}
  {onclick}
>
  <Icon class="size-5" aria-hidden="true" />
  {#if attention}
    <span
      class="absolute top-2.5 right-2.5 size-2 bg-[#d2b07a]"
      aria-hidden="true"
    ></span>
  {/if}
</button>
