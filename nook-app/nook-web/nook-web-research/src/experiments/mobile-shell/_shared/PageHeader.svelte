<!-- A pushed page's header: a dotted Back box that returns one level,
and optional icon buttons on the right. -->
<script lang="ts">
  import { ArrowLeft } from '@lucide/svelte'
  import type { Snippet } from 'svelte'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell, actions }: { shell: Shell; actions?: Snippet } = $props()
</script>

<header
  class="flex h-16 shrink-0 items-center gap-1 px-4 pt-[env(safe-area-inset-top)]"
>
  <button
    type="button"
    class={mobile.back}
    data-testid="back"
    onclick={() => shell.back()}
  >
    <ArrowLeft class="size-4" aria-hidden="true" />
    Back
  </button>
  <span class="flex-1"></span>
  {#if actions}
    <div class="-mr-2 flex items-center">{@render actions()}</div>
  {/if}
</header>
