<script lang="ts">
  import { Asterisk, Fingerprint, Info, Lock, Smartphone, Vault } from '@lucide/svelte'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const group = $props.id()
  let current = $state(0)
  // The selected keyring may have several members with different protection.
  const access = $derived.by(() => {
    switch (vault.deviceProtectionStatus) {
      case DeviceProtectionStatus.Pin:
        return {
          illustration: Asterisk,
          steps: [I18N_KEYS.WorkspaceUnlockHelpPin, I18N_KEYS.WorkspaceUnlockHelpPinEnter],
        }
      case DeviceProtectionStatus.Passkey:
        return {
          illustration: Fingerprint,
          steps: [I18N_KEYS.WorkspaceUnlockHelpPasskey, I18N_KEYS.WorkspaceUnlockHelpPasskeyChoose],
        }
      case DeviceProtectionStatus.Loading:
      case DeviceProtectionStatus.Missing:
      case DeviceProtectionStatus.Plaintext:
      case DeviceProtectionStatus.PinSetup:
      case DeviceProtectionStatus.Unlocked:
      case DeviceProtectionStatus.Error:
        return {
          illustration: Lock,
          steps: [I18N_KEYS.WorkspaceUnlockHelpProfile, I18N_KEYS.WorkspaceUnlockHelpProfileRetry],
        }
    }
  })
  const topics = $derived([
    {
      id: 'identity-unlock-help',
      label: I18N_KEYS.NavDevicesAccess,
      title: I18N_KEYS.WorkspaceUnlockHelp,
      ...access,
    },
    {
      id: 'identity-missing-vault-help',
      label: I18N_KEYS.WorkspaceSectionVaults,
      illustration: Vault,
      title: I18N_KEYS.WorkspaceMissingVault,
      steps: [I18N_KEYS.WorkspaceMissingVaultHint, I18N_KEYS.WorkspaceMissingVaultChoose],
    },
    {
      id: 'identity-lost-device-help',
      label: I18N_KEYS.WorkspaceSectionDevices,
      illustration: Smartphone,
      title: I18N_KEYS.WorkspaceLostDevice,
      steps: [I18N_KEYS.WorkspaceLostDeviceHint, I18N_KEYS.WorkspaceLostDeviceRemove],
      caution: I18N_KEYS.WorkspaceLostDeviceCaution,
    },
  ] as const)

  function navigate(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    switch (event.key) {
      case 'Home':
        current = 0
        break
      case 'End':
        current = topics.length - 1
        break
      case 'ArrowRight':
        current = (current + 1) % topics.length
        break
      case 'ArrowLeft':
        current = (current + topics.length - 1) % topics.length
        break
      default:
        return
    }
    event.preventDefault()
    document.getElementById(`${group}-tab-${current}`)?.focus()
  }
</script>

<section
  class="nk-identity-card-panel nk-frame-tab min-w-0 px-4 pt-2 sm:px-6"
  aria-labelledby={group}
  data-testid="identity-card-locked"
>
  <header>
    <h2 id={group} class="font-mono text-xs font-medium tracking-widest text-muted-foreground uppercase">
      {vault.t(I18N_KEYS.WorkspaceQuickHelp)}
    </h2>
    <div role="tablist" aria-labelledby={group} aria-orientation="horizontal">
      {#each topics as topic, index (topic.id)}
        <button
          type="button"
          role="tab"
          id={`${group}-tab-${index}`}
          aria-selected={index === current}
          aria-controls={`${group}-panel-${index}`}
          tabindex={index === current ? 0 : -1}
          data-testid={`${topic.id}-tab`}
          onclick={() => (current = index)}
          onkeydown={navigate}
        >
          {vault.t(topic.label)}
        </button>
      {/each}
    </div>
  </header>
  {#each topics as topic, index (topic.id)}
    <div
      role="tabpanel"
      id={`${group}-panel-${index}`}
      aria-labelledby={`${group}-tab-${index}`}
      hidden={index !== current}
      tabindex="0"
      data-testid={topic.id}
    >
      <h3 class="flex items-center gap-3 text-lg font-semibold leading-snug tracking-tight text-foreground">
        <topic.illustration class="size-5 shrink-0 text-primary" aria-hidden="true" />
        {vault.t(topic.title)}
      </h3>
      <ol class="mt-4 grid gap-3 text-sm text-pretty">
        {#each topic.steps as step (step)}
          <li>{vault.t(step)}</li>
        {/each}
      </ol>
      {#if 'caution' in topic}
        <p class="mt-3 flex items-start gap-2 text-[0.8125rem] text-pretty text-muted-foreground">
          <Info class="mt-0.5 mx-0.5 size-4 shrink-0" aria-hidden="true" />
          {vault.t(topic.caution)}
        </p>
      {/if}
    </div>
  {/each}
</section>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    column-gap: 1.5rem;
    border-bottom: 1px solid var(--border);
  }
  [role='tablist'] {
    display: flex;
    gap: 1.5rem;
  }
  button {
    min-height: 2.75rem;
    font-size: 0.875rem;
    font-weight: 500;
    color: var(--muted-foreground);
  }
  button:hover {
    color: var(--foreground);
  }
  button[aria-selected='true'] {
    color: var(--primary);
    box-shadow: inset 0 -2px var(--primary);
  }
  [role='tabpanel'] {
    padding-block: 1.5rem 2rem;
  }
  ol {
    padding-inline-start: 1.25rem;
    list-style-type: decimal-leading-zero;
  }
  li {
    padding-inline-start: 0.75rem;
  }
  li::marker {
    content: counter(list-item, decimal-leading-zero);
    color: var(--muted-foreground);
    font-family: var(--font-mono);
    font-size: 0.75rem;
    font-weight: 500;
  }
  button:focus-visible,
  [role='tabpanel']:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -3px;
  }
  @media (width < 32rem) {
    header {
      padding-top: 0.5rem;
    }
    [role='tablist'] {
      width: 100%;
      justify-content: space-between;
      gap: 0.5rem;
    }
    button {
      font-size: 0.8125rem;
    }
    [role='tabpanel'] {
      padding-block: 1rem 1.5rem;
    }
  }
</style>
