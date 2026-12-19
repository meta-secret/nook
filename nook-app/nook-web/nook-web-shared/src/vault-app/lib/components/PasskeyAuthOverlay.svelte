<script lang="ts">
  import { MobileViewport } from './mobile-shell/mobile-shell.svelte'
  import MobileLoginPage from './login/MobileLoginPage.svelte'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import SetupDockBack from '$lib/components/login/SetupDockBack.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import DeviceProtectionGate from '$lib/components/DeviceProtectionGate.svelte'
  import { DeviceProtectionGateFrame } from '$lib/components/device-protection-gate-state'

  let {
    vault,
    getTarget = () => document.body,
    onDismiss,
    initializeSession = true,
    onProtectionReady = () => {},
  }: {
    vault: VaultState
    getTarget?: () => HTMLElement
    initializeSession?: boolean
    onProtectionReady?: () => void
    onDismiss?: () => void
  } = $props()

  const viewport = new MobileViewport()

  function handleBeforeProtectionAction(): void {}

  function showPrompt(node: HTMLDialogElement) {
    node.showModal()
    return () => node.close()
  }

  function portal(node: HTMLElement) {
    getTarget().appendChild(node)
    return () => node.remove()
  }
</script>

{#if viewport.compact}
  <MobileLoginPage>
    <section
      class="mx-auto w-full max-w-md px-4 py-4"
      data-testid="passkey-auth-overlay"
      aria-label={vault.t(vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase
        ? I18N_KEYS.DeviceProtectionDevicePassphraseTitle
        : I18N_KEYS.DeviceProtectionTitle)}
    >
      {#if onDismiss}
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="passkey-auth-overlay-dismiss"
          disabled={vault.isVerifying}
          onBack={onDismiss}
        />
      {/if}
      {@render gate()}
    </section>
  </MobileLoginPage>
{:else if onDismiss && vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase}
  <dialog
    class="fixed inset-0 m-auto w-[min(100vw-2rem,22rem)] max-w-none overflow-visible rounded-xl border-0 bg-transparent p-0 font-sans text-foreground backdrop:bg-black/50"
    data-testid="passkey-auth-overlay"
    aria-label={vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseTitle)}
    data-passkey-overlay
    oncancel={(event) => {
      event.preventDefault()
      if (!vault.isVerifying) onDismiss?.()
    }}
    {@attach showPrompt}
  >
    {@render prompt()}
  </dialog>
{:else}
  <div
    class="fixed top-16 right-4 z-50 w-[min(100vw-2rem,22rem)] font-sans text-foreground animate-in fade-in slide-in-from-top-2 duration-200"
    data-testid="passkey-auth-overlay"
    role="dialog"
    aria-label={vault.t(vault.deviceProtectionStatus === DeviceProtectionStatus.DevicePassphrase
      ? I18N_KEYS.DeviceProtectionDevicePassphraseTitle
      : I18N_KEYS.DeviceProtectionTitle)}
    data-passkey-overlay
    {@attach portal}
  >
    {@render prompt()}
  </div>
{/if}

{#snippet prompt()}
  <div
    style:--device-passphrase-heading-inset={onDismiss ? '2.5rem' : '0px'}
    class="relative max-h-[calc(100svh-5rem)] overflow-y-auto rounded-xl border border-border/60 bg-background/95 shadow-xl shadow-black/25 backdrop-blur-md"
  >
    {#if onDismiss}
      <div class="absolute top-3 left-3 z-10">
        <SetupDockBack
          label={vault.t(I18N_KEYS.CommonBack)}
          testId="passkey-auth-overlay-dismiss"
          disabled={vault.isVerifying}
          onBack={onDismiss}
        />
      </div>
    {/if}
    {@render gate()}
  </div>
{/snippet}

{#snippet gate()}
  <DeviceProtectionGate
    {vault}
    frame={DeviceProtectionGateFrame.SetupStep}
    creationOnly={false}
    {initializeSession}
    recoveryAppId={vault.deviceId}
    onBeforeProtectionAction={handleBeforeProtectionAction}
    {onProtectionReady}
  />
{/snippet}
