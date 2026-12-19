<!--
A tab's own header on a phone: the keyring's name leads and opens the
keyrings sheet; Lock (its only place on a phone) and the vault's actions sit
on the right.
-->
<script lang="ts">
  import { ChevronDown, EllipsisVertical, Lock } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import { keyringMonogram } from '$lib/components/keyrings/keyring-card-model'

  let {
    vault,
    keyringName,
    vaultName,
    onKeyrings,
    onLock,
    onVaultActions,
  }: {
    vault: VaultState
    keyringName: string
    vaultName: string
    onKeyrings: () => void
    onLock: () => void
    onVaultActions: () => void
  } = $props()

  const vaultId = $props.id()
  const switchLabel = $derived.by(() => {
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceMobileSwitchKeyring,
      replacements: { name: keyringName },
    }
    return vault.t(request)
  })
</script>

<header class="nk-phone-header" data-testid="mobile-header">
  <Button
    variant="plain"
    class="flex h-11 min-w-0 items-center gap-2.5 pr-2 pl-1 hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
    aria-haspopup="dialog"
    aria-label={switchLabel}
    {...vaultName ? { 'aria-describedby': vaultId } : {}}
    data-testid="mobile-keyring-switcher"
    onclick={onKeyrings}
  >
    <span class="nk-monogram nk-monogram-sm" aria-hidden="true">
      {keyringMonogram(keyringName)}
    </span>
    <span class="grid min-w-0 text-start">
      <span class="truncate text-[1.0625rem] leading-tight font-semibold"
        >{keyringName}</span
      >
      {#if vaultName}
        <span
          id={vaultId}
          class="truncate text-xs text-muted-foreground"
          data-testid="mobile-vault-name">{vaultName}</span
        >
      {/if}
    </span>
    <ChevronDown
      class="size-4 shrink-0 text-muted-foreground"
      aria-hidden="true"
    />
  </Button>
  <span class="flex-1"></span>
  <Button
    variant="header-tool"
    class="inline-flex shrink-0"
    aria-label={vault.t(I18N_KEYS.WorkspaceLock)}
    title={vault.t(I18N_KEYS.WorkspaceLock)}
    data-testid="mobile-lock-btn"
    onclick={onLock}
  >
    <Lock class="size-5" aria-hidden="true" />
  </Button>
  <Button
    variant="header-tool"
    class="inline-flex shrink-0"
    aria-label={vault.t(I18N_KEYS.WorkspaceMobileVaultActions)}
    title={vault.t(I18N_KEYS.WorkspaceMobileVaultActions)}
    aria-haspopup="dialog"
    data-testid="mobile-vault-actions-btn"
    onclick={onVaultActions}
  >
    <EllipsisVertical class="size-5" aria-hidden="true" />
  </Button>
</header>
