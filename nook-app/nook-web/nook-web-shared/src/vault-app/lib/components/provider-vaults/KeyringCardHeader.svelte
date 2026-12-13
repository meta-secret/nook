<!--
The head of one keyring a provider holds: a tile that shows whether it opens
here, its three-word ID and any known name, one standing tag, and what its
public log tells. The plan list and setup's list both open their cards with
it; setup's tag says what this browser's passkey is to the keyring instead.
-->
<script lang="ts">
  import KeyringOrigin from './KeyringOrigin.svelte'
  import { CircleCheck, KeyRound, Lock } from '@lucide/svelte'
  import type { ProviderKeyringChoice, ProviderKeyringLog } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { KeyringDecisionText } from '$lib/components/provider-vaults/keyring-plan.svelte'
  import { KeyringCardTag } from '$lib/components/provider-vaults/keyring-card-tag'

  let {
    vault,
    choice,
    tag = KeyringCardTag.Standing,
    compact = false,
    receiverNames = false,
  }: {
    vault: VaultState
    choice: ProviderKeyringChoice
    tag?: KeyringCardTag
    compact?: boolean
    receiverNames?: ReadonlySet<string> | false
  } = $props()

  const text = $derived(new KeyringDecisionText(vault))
  const standing = $derived(choice.standing)
  const name = $derived(text.name(choice))
  const words = $derived(choice.keyring.words.join('-'))

  const publicId = $derived(words || choice.keyring.shortId)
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
    tag === KeyringCardTag.Setup && choice.setup.kind === 'inUse'
      ? vault.t(I18N_KEYS.FirstRunIdentityInUse)
      : text.standing(choice),
  )

  const StatusIcon = $derived.by(() => {
    switch (standing.kind) {
      case 'thisBrowser':
      case 'otherKeyringHere':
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

  /** What the keyring's public control log tells, where it was read. */
  function facts(log: ProviderKeyringLog): readonly string[] {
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
        data-testid="provider-vault-keyring"
        title={choice.keyring.keyringId}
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
        data-testid="provider-keyring-standing"
      >
        {tagLine}
      </span>
    </div>
    {#if !compact || (!receiverNames && name !== words)}
      <p class="nk-spec" data-testid="provider-keyring-facts">
        {#if !receiverNames && name !== words}
          <span>{words}</span>
        {/if}
        {#if !compact}
          {#each facts(choice.keyring.log) as line (line)}
            <span data-testid="provider-vault-keyring-log">{line}</span>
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
