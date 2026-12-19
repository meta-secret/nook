<script lang="ts">
  import { ChevronDown, EllipsisVertical, Lock } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '$lib/components/ui/button'
  import { keyringMonogram } from '$lib/components/keyrings/keyring-card-model'

  let {
    vault,
    vaultName,
    canSwitchVault,
    onKeyrings,
    onLock,
    onVaultActions,
  }: {
    vault: VaultState
    vaultName: string
    canSwitchVault: boolean
    onKeyrings: () => void
    onLock: () => void
    onVaultActions: () => void
  } = $props()

  const switchLabel = $derived.by(() => {
    if (!canSwitchVault) return `${vaultName} · ${vault.t(I18N_KEYS.SettingsMoreOptions)}`
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.WorkspaceMobileSwitchVault,
      replacements: { name: vaultName },
    }
    return vault.t(request)
  })
</script>

<header class="nk-phone-header" data-testid="mobile-header">
  <Button
    variant="plain"
    class="flex h-11 min-w-0 items-center gap-2.5 pr-2 pl-1 hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
    aria-label={switchLabel}
    data-testid="mobile-keyring-switcher"
    onclick={onKeyrings}
  >
    <span class="nk-monogram nk-monogram-sm" aria-hidden="true">
      {keyringMonogram(vaultName)}
    </span>
    <span class="truncate text-[1.0625rem] leading-tight font-semibold"
      data-testid="mobile-vault-name">{vaultName}</span
    >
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
    data-testid="mobile-vault-actions-btn"
    onclick={onVaultActions}
  >
    <EllipsisVertical class="size-5" aria-hidden="true" />
  </Button>
</header>
