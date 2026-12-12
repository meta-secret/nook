<!--
The head of one identity a provider holds: a tile that shows whether it opens
here, its three-word ID and any known name, one standing tag, and what its
public log tells. The plan list and setup's list both open their cards with
it; setup's tag says what this browser's passkey is to the identity instead.
-->
<script lang="ts">
  import KeyringOrigin from './KeyringOrigin.svelte'
  import { CircleCheck, KeyRound, Lock } from '@lucide/svelte'
  import type { ProviderIdentityChoice, ProviderIdentityLog } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { IdentityDecisionText } from '$lib/components/provider-vaults/identity-plan.svelte'
  import { IdentityCardTag } from '$lib/components/provider-vaults/identity-card-tag'

  let {
    vault,
    choice,
    tag = IdentityCardTag.Standing,
    compact = false,
    receiverNames = false,
  }: {
    vault: VaultState
    choice: ProviderIdentityChoice
    tag?: IdentityCardTag
    compact?: boolean
    receiverNames?: ReadonlySet<string> | false
  } = $props()

  const text = $derived(new IdentityDecisionText(vault))
  const standing = $derived(choice.standing)
  const name = $derived(text.name(choice))
  const words = $derived(choice.identity.words.join('-'))

  const publicId = $derived(words || choice.identity.shortId)
  // Native device creation uses Personal even when the browser language changes.
  const idFirst = $derived(
    receiverNames &&
      (!name.trim() ||
        name === publicId ||
        name === 'Personal' ||
        name === vault.t(I18N_KEYS.FirstRunNamePlaceholder) ||
        receiverNames.has(name.trim())),
  )
  const secondary = $derived(idFirst ? name.trim() : publicId)

  const tagLine = $derived(
    tag === IdentityCardTag.Setup && choice.setup.kind === 'inUse'
      ? vault.t(I18N_KEYS.FirstRunIdentityInUse)
      : text.standing(choice),
  )

  const StatusIcon = $derived.by(() => {
    switch (standing.kind) {
      case 'thisBrowser':
      case 'otherIdentityHere':
      case 'openedByPasskey':
      case 'joinApproved':
      case 'passkeyInUse':
        return CircleCheck
      case 'joinRequested':
      case 'joinDenied':
      case 'deviceKeyNotMember':
      case 'notOpened':
        return Lock
      case 'unchecked':
        return KeyRound
    }
  })

  /** What the identity's public control log tells, where it was read. */
  function facts(log: ProviderIdentityLog): readonly string[] {
    switch (log.state) {
      case 'absent':
        return []
      case 'read': {
        const devices: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.ProviderVaultsDevices,
          replacements: { count: String(log.devices) },
        }
        const vaults: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.ProviderVaultsIdentityVaults,
          replacements: { count: String(log.vaults) },
        }
        return [vault.t(devices), vault.t(vaults)]
      }
    }
  }
</script>

<header class="flex items-start gap-3">
  <span
    class={receiverNames ? 'pt-1 text-muted-foreground' : 'nk-tile nk-tile-sm'}
    aria-hidden="true"
  >
    <StatusIcon class="size-4" />
  </span>
  <div class="min-w-0 flex-1 space-y-1">
    <div class="flex flex-col items-start gap-1">
      <p
        class="max-w-full text-sm font-semibold text-foreground"
        class:truncate={!receiverNames}
        class:break-words={Boolean(receiverNames)}
        class:font-mono={Boolean(idFirst)}
        data-testid="provider-vault-identity"
        title={choice.identity.identityId}
      >
        {idFirst ? publicId : name}
      </p>
      {#if receiverNames && secondary && name !== publicId}
        <p
          class="text-xs text-muted-foreground break-words max-w-full"
          class:font-mono={!idFirst}
          data-testid="receiver-keyring-detail"
        >
          {secondary}
        </p>
      {/if}
      <span
        class={StatusIcon === CircleCheck
          ? 'text-sm text-success'
          : 'text-sm text-muted-foreground'}
        data-testid="provider-identity-standing"
      >
        {tagLine}
      </span>
    </div>
    {#if !compact || (!receiverNames && name !== words)}
      <p class="nk-spec" data-testid="provider-identity-facts">
        {#if !receiverNames && name !== words}
          <span>{words}</span>
        {/if}
        {#if !compact}
          {#each facts(choice.identity.log) as line (line)}
            <span data-testid="provider-vault-identity-log">{line}</span>
          {/each}
        {/if}
      </p>
    {/if}
    <KeyringOrigin
      {vault}
      site={choice.details.site}
      createdAt={choice.details.created_at}
    />
  </div>
</header>
