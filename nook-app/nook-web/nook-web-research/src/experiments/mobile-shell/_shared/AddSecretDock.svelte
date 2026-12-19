<!-- The secrets list's docked actions: Add secret leads in brushed steel;
Import is a smaller boxed alternative beside it. -->
<script lang="ts">
  import { Download, Plus } from '@lucide/svelte'
  import { Screen, Sheet } from './model'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()
</script>

<div class="{mobile.dock} flex items-center gap-2.5">
  <button
    type="button"
    class={mobile.lead}
    data-testid="add-secret"
    onclick={() => shell.open(Screen.AddSecret)}
  >
    <Plus class="size-5" aria-hidden="true" /> Add secret
  </button>
  <button
    type="button"
    class={mobile.alt}
    data-testid="import"
    onclick={() => shell.show(Sheet.Import)}
  >
    <Download class="size-3.5" aria-hidden="true" /> Import
  </button>
</div>
