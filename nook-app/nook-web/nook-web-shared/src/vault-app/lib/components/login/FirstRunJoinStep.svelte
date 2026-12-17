<!--
This browser's key is not a member of the keyring picked, so setup asked to
join it. A device that is already a member approves the request on its
Devices page, where it sees this browser's device id; the same id shows
here to compare. There is no polling: Check again reads the answer.
-->
<script lang="ts">
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { DeviceIdLabel } from "$lib/components/settings/device-id-label";
  import { Lock, RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import FirstRunBackLink from './FirstRunBackLink.svelte'
  import FirstRunMilestone from './FirstRunMilestone.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'
  import { FirstRunJoinKind } from '$lib/vault/keyring-join-wait'

  let {
    vault,
    continuation,
  }: {
    vault: VaultState
    continuation?: {
      label: string
      check: () => Promise<void>
      leave: () => void
    }
  } = $props()

  const actions = $derived(new FirstRunActions(vault))
  let checking = $state(false)
  const keyring = $derived(
    continuation
      ? continuation.label
      : vault.firstRunJoin.kind === FirstRunJoinKind.Asked
        ? vault.firstRunJoin.join.label
        : '',
  )

  async function check(): Promise<void> {
    checking = true
    try {
      if (continuation) await continuation.check()
      else await actions.checkJoin()
    } finally {
      checking = false
    }
  }
  const header = WelcomeHeader.current()
</script>

<section
  {@attach header?.attach}
  class="setup-page mx-auto grid w-full max-w-md gap-6 pt-4 sm:py-10"
  data-testid="first-run-join-step"
>
  <div class="grid gap-4">
    <FirstRunBackLink
      {vault}
      testId="first-run-join-back"
      disabled={checking || vault.isVerifying}
      onBack={continuation ? continuation.leave : () => actions.backFromKeyring()}
    />
    {#if continuation || vault.firstRunJoin.kind === FirstRunJoinKind.Asked}
      <FirstRunMilestone label={vault.t(I18N_KEYS.FirstRunJoinRequestSent)} />
    {/if}
  </div>

  <div class="space-y-2">
    <h1
      class="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-foreground"
    >
      {vault.t(I18N_KEYS.FirstRunJoinTitle)}
    </h1>
    <p class="text-base text-pretty text-muted-foreground">
      {vault.t(I18N_KEYS.FirstRunJoinBody)}
    </p>
  </div>

  <div class="space-y-4 rounded-lg bg-card p-4">
    <div class="flex items-center gap-3">
      <span class="shrink-0 text-[var(--success)]" aria-hidden="true">
        <Lock class="size-5" />
      </span>
      <p
        class="min-w-0 flex-1 [overflow-wrap:anywhere] text-base font-semibold text-foreground"
        data-testid="first-run-join-keyring"
      >
        {keyring}
      </p>
      <span class="max-w-[45%] text-sm text-muted-foreground [overflow-wrap:anywhere]"
        >{vault.t(I18N_KEYS.AccessCheckIdentityRequested)}</span
      >
    </div>
    <div class="space-y-1">
      <p class="nk-label">{vault.t(I18N_KEYS.FirstRunJoinCompare)}</p>
      <p
        class="font-mono text-sm break-all text-foreground"
        data-testid="first-run-join-device"
      >
        {vault.t(DeviceIdLabel.message(vault.deviceId))}
      </p>
    </div>
  </div>

  <div class="max-sm:mt-auto">
    <Button
      class="min-h-12 w-full"
      type="button"
      data-testid="first-run-join-check"
      disabled={checking || vault.isVerifying}
      onclick={() => void check()}
    >
      {#if checking}
        <RefreshCw class="size-4 motion-safe:animate-spin" />
      {/if}
      {vault.t(I18N_KEYS.FirstRunJoinCheck)}
    </Button>
  </div>
</section>
