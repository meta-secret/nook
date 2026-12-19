<!-- The keyring's Recovery phrase, shown once as a full page to write down. -->
<script lang="ts">
  import { Check } from '@lucide/svelte'
  import Heading from './Heading.svelte'
  import { recoveryWords } from './seed'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()
</script>

<div class="flex min-h-0 flex-1 flex-col">
  <div class="min-h-0 flex-1 overflow-y-auto px-5 pt-2 pb-6">
    <Heading
      eyebrow="Recovery phrase · {shell.keyring.name}"
      title="Write these 12 words down"
      sub="They restore {shell.keyring.name} if every device is lost."
    />
    <ol class="grid grid-cols-2 gap-px">
      {#each recoveryWords as word, index (word)}
        <li class="flex items-baseline gap-3 bg-[#181b1e] px-4 py-3">
          <span class="w-5 text-right font-mono text-[11px] text-[#5d6268]"
            >{index + 1}</span
          >
          <span class="font-mono text-[15px] text-[#e9e8e4]">{word}</span>
        </li>
      {/each}
    </ol>
  </div>
  <div class={mobile.dock}>
    <button
      type="button"
      class={mobile.lead}
      data-testid="recovery-saved"
      onclick={() => shell.saveRecovery()}
    >
      <Check class="size-5" aria-hidden="true" /> I wrote them down
    </button>
  </div>
</div>
