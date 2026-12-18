<script lang="ts">
  import { Input, type InputEditEvent } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { RefreshCw, ShieldCheck } from '@lucide/svelte'
  import { Button } from '$lib/components/ui/button'
  import { untrack, type Snippet } from 'svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { VaultNameHint } from './login-vault-name-form'

  const VAULT_NAME_MAX_LENGTH = 64

  let {
    vault,
    isVerifying,
    isInitializing,
    submitLabel,
    busyLabel = '',
    disabled = false,
    onboarding = false,
    initialName = '',
    testId = 'login-create-device-vault-btn',
    hint = VaultNameHint.Shown,
    onNameChange,
    onCreate,
    beside,
  }: {
    vault: VaultState
    isVerifying: boolean
    isInitializing: boolean
    submitLabel: string
    busyLabel?: string
    disabled?: boolean
    onboarding?: boolean
    initialName?: string
    testId?: string
    hint?: VaultNameHint
    onNameChange?: (name: string) => void
    onCreate: (label: string) => void | Promise<void>
    /** Another answer to the same question, beside the submit button: a
     * quieter control such as Not now. */
    beside?: Snippet
  } = $props()

  let vaultName = $state(untrack(() => initialName))

  const isBusy = $derived(isVerifying || isInitializing || disabled)
  const trimmedName = $derived(vaultName.trim())
  const canSubmit = $derived(
    trimmedName.length > 0 && trimmedName.length <= VAULT_NAME_MAX_LENGTH,
  )

  async function handleSubmit() {
    if (!canSubmit || isBusy) return
    await onCreate(trimmedName)
  }
</script>

<div class="space-y-3" class:vault-name-form={onboarding} data-testid="login-vault-name-form">
  <div class="space-y-1.5">
    <Label
      variant={onboarding ? 'sr-only' : 'default'}
      for="login-vault-name"
    >
      {vault.t(I18N_KEYS.LoginVaultNameLabel)}
    </Label>
    <Input
      variant="plain"
      id="login-vault-name"
      type="text"
      class="{onboarding
        ? 'device-setup-input'
        : ''} h-10 w-full rounded-none border border-input bg-background px-3 text-sm text-foreground outline-none transition-colors placeholder:text-muted-foreground focus-visible:border-foreground/40 focus-visible:ring-2 focus-visible:ring-ring"
      placeholder={vault.t(I18N_KEYS.LoginVaultNamePlaceholder)}
      maxlength={VAULT_NAME_MAX_LENGTH}
      autocomplete="off"
      data-testid="login-vault-name-input"
      bind:value={vaultName}
      oninput={(event: InputEditEvent) => onNameChange?.(event.currentTarget.value)}
      disabled={isBusy}
      onkeydown={(event: KeyboardEvent) => {
        if (event.key === 'Enter') {
          event.preventDefault()
          void handleSubmit()
        }
      }}
    />
    {#if hint === VaultNameHint.Shown}
      <p class="text-xs text-muted-foreground text-pretty">
        {vault.t(I18N_KEYS.LoginVaultNameHint)}
      </p>
    {/if}
  </div>

  <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
    <Button
      type="button"
      class={onboarding
        ? 'device-setup-primary w-full'
        : 'nk-go w-full sm:w-auto sm:min-w-[180px]'}
      data-testid={testId}
      disabled={isBusy || !canSubmit}
      onclick={() => void handleSubmit()}
    >
      {#if isVerifying}
        <RefreshCw class="size-4 animate-spin" />
        {busyLabel || vault.t(I18N_KEYS.LoginCreatingVault)}
      {:else if isInitializing}
        <RefreshCw class="size-4 animate-spin" />
        {vault.t(I18N_KEYS.OnboardingLoadingEngine)}
      {:else}
        {#if !onboarding}<ShieldCheck class="size-4" />{/if}
        {submitLabel}
      {/if}
    </Button>
    {@render beside?.()}
  </div>
</div>

<style>
  @media (width < 40rem) {
    .vault-name-form {
      display: flex;
      flex-direction: column;
      flex: 1 0 auto;
    }
    .vault-name-form > div:last-child {
      margin-top: auto;
    }
  }
</style>
