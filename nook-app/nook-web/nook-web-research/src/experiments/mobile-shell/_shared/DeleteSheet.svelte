<!-- Confirm deleting this browser's Nook data: what goes, whether any copy
survives elsewhere, a destructive lead and a smaller boxed Cancel. -->
<script lang="ts">
  import { Trash2 } from '@lucide/svelte'
  import BottomSheet from './BottomSheet.svelte'
  import { SyncStage } from './model'
  import { keyrings, vaults } from './seed'
  import { mobile } from './mobile-ui'
  import type { Shell } from './shell.svelte'

  let { shell }: { shell: Shell } = $props()

  const local = $derived(shell.sync === SyncStage.LocalOnly)
  const gone = $derived([
    { label: 'Keyrings', value: keyrings.length },
    { label: 'Vaults', value: vaults.length },
    { label: 'Secrets', value: shell.secrets.length },
  ])
</script>

<BottomSheet
  {shell}
  eyebrow="This browser"
  title="Delete Nook data?"
  testid="delete-confirm"
>
  <div class="grid grid-cols-3 gap-px">
    {#each gone as item (item.label)}
      <div class="bg-[#1b1e21] px-3 py-3">
        <p class="text-[20px] font-semibold">{item.value}</p>
        <p class="mt-0.5 text-[12px] text-[#80858c]">{item.label}</p>
      </div>
    {/each}
  </div>
  <p
    class="mt-4 text-[14px] leading-relaxed {local
      ? 'text-[#e3a49c]'
      : 'text-[#a4a8ae]'}"
  >
    {local
      ? 'Nothing else holds a copy. They are gone for good.'
      : 'Google Drive keeps a copy. Sign in again to restore.'}
  </p>
  <div class="mt-5 flex flex-col gap-2.5">
    <button
      type="button"
      class={mobile.danger}
      data-testid="delete-lead"
      onclick={() => shell.erase()}
    >
      <Trash2 class="size-5" aria-hidden="true" /> Delete data
    </button>
    <button
      type="button"
      class="{mobile.alt} min-w-40 self-center"
      data-testid="delete-cancel"
      onclick={() => shell.close()}
    >
      Cancel
    </button>
  </div>
</BottomSheet>
