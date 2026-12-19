<script lang="ts">
  import { Check, Copy } from '@lucide/svelte'
  import { onMount, type Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { enrollmentBrowser } from '$lib/enrollment/code'
  import { CopiedInviteField } from './invite-row-state'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault, account, inviteCode, done, copied, copyAddress }: {
    vault: VaultState
    account: string
    inviteCode: Snippet
    done: Snippet
    copied: CopiedInviteField
    copyAddress: (address: string) => Promise<void>
  } = $props()

  const address = enrollmentBrowser.getJoinAddress()
  let heading: HTMLHeadingElement
  onMount(() => heading.focus())
</script>

<section class="grid min-w-0 grid-cols-1 gap-4" data-testid="drive-join-steps">
  <h2
    bind:this={heading}
    tabindex="-1"
    class="text-xl font-semibold tracking-tight focus:outline-none"
    data-testid="drive-join-steps-title"
  >
    {vault.t(I18N_KEYS.AddDeviceDriveOtherDevice)}
  </h2>
  <ol class="grid min-w-0 list-decimal gap-3 ps-5 text-sm leading-relaxed marker:font-semibold">
    <li>
      {vault.t(I18N_KEYS.AddDeviceDriveOpenNook)}
      {#if address}
        <div class="mt-1 flex min-w-0 flex-wrap items-center gap-2">
          <bdi
            class="min-w-0 flex-[1_1_12rem] select-all font-medium [overflow-wrap:anywhere]"
            data-testid="drive-join-address">{address}</bdi
          >
          <Button
            variant="outline"
            class="h-auto min-h-11 max-w-full whitespace-normal"
            data-testid="drive-copy-join-address"
            onclick={() => address && copyAddress(address)}
          >
            {#if copied === CopiedInviteField.Address}
              <Check size={16} aria-hidden="true" />
              {vault.t(I18N_KEYS.AddDeviceCopied)}
            {:else}
              <Copy size={16} aria-hidden="true" />
              {vault.t(I18N_KEYS.AddDeviceDriveCopyAddress)}
            {/if}
          </Button>
        </div>
        {#if copied === CopiedInviteField.AddressFailed}
          <p role="status">{vault.t(I18N_KEYS.AddDeviceDriveCopyAddressFailed)}</p>
        {/if}
      {/if}
    </li>
    {#if !address}
      <li>{vault.t(I18N_KEYS.AddDeviceDriveChooseJoin)}</li>
    {/if}
    <li>
      {vault.t(I18N_KEYS.AddDeviceDriveSignIn)}
      <bdi class="block font-semibold [overflow-wrap:anywhere]" data-testid="onboard-passphrase-guidance">{account}</bdi>
    </li>
    <li>{vault.t(I18N_KEYS.AddDeviceDrivePasskey)}</li>
  </ol>
  {@render inviteCode()}
  {@render done()}
</section>
