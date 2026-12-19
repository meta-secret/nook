<!-- After Delete data: this browser holds nothing, and setting up again is the
only way forward. -->
<script lang="ts">
  import { RotateCcw } from '@lucide/svelte'
  import Heading from './Heading.svelte'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()
</script>

<div class="flex min-h-0 flex-1 flex-col" data-testid="erased">
  <div class="flex flex-1 flex-col justify-center px-5">
    <Heading
      eyebrow="Deleted"
      title="This browser holds no Nook data"
      sub="Keyrings, vaults and the Passphrase are gone from here."
    />
  </div>
  <div class={mobile.dock}>
    <button
      type="button"
      class={mobile.lead}
      data-testid="erased-reset"
      onclick={() => shell.reset()}
    >
      <RotateCcw class="size-5" aria-hidden="true" /> Set up Nook
    </button>
  </div>
</div>
