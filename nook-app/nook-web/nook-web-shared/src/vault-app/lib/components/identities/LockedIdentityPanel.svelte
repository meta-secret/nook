<script lang="ts">
  import { Asterisk, Fingerprint, Info, KeyRound, Lock, MonitorSmartphone, Smartphone, Vault } from '@lucide/svelte'
  import { MediaQuery } from 'svelte/reactivity'
  import { DeviceProtectionStatus } from '$app-wasm'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()

  const group = $props.id()
  const split = new MediaQuery('(min-width: 40rem)')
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
      icon: KeyRound,
      label: I18N_KEYS.NavDevicesAccess,
      title: I18N_KEYS.WorkspaceUnlockHelp,
      ...access,
    },
    {
      id: 'identity-missing-vault-help',
      icon: Vault,
      label: I18N_KEYS.WorkspaceSectionVaults,
      illustration: Vault,
      title: I18N_KEYS.WorkspaceMissingVault,
      steps: [I18N_KEYS.WorkspaceMissingVaultHint, I18N_KEYS.WorkspaceMissingVaultChoose],
    },
    {
      id: 'identity-lost-device-help',
      icon: MonitorSmartphone,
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
      case 'ArrowDown':
        current = (current + 1) % topics.length
        break
      case 'ArrowLeft':
      case 'ArrowUp':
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
  class="nk-identity-card-panel nk-frame-tab reader min-w-0"
  class:split={split.current}
  aria-labelledby={group}
  data-testid="identity-card-locked"
>
  <div class="rail">
    <h2 id={group} class="font-mono text-xs font-medium tracking-widest text-muted-foreground uppercase">
      {vault.t(I18N_KEYS.WorkspaceQuickHelp)}
    </h2>
    <div role="tablist" aria-labelledby={group} aria-orientation={split.current ? 'vertical' : 'horizontal'}>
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
          <topic.icon class="size-4 shrink-0" aria-hidden="true" />
          {vault.t(topic.label)}
        </button>
      {/each}
    </div>
  </div>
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
  .reader {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    padding: 1px;
  }
  .split {
    grid-template-columns: max(11rem, 27%) minmax(0, 1fr);
  }
  .rail {
    background: var(--recess);
    padding: 1rem 0.5rem 0;
  }
  .split .rail {
    padding: 1.375rem 0.75rem;
  }
  h2 {
    margin: 0 0.75rem 0.625rem;
  }
  [role='tablist'] {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 0.25rem;
  }
  .split [role='tablist'] {
    grid-template-columns: minmax(0, 1fr);
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    min-height: 2.75rem;
    font-size: 0.875rem;
    font-weight: 500;
    color: var(--muted-foreground);
  }
  .split button {
    justify-content: start;
    padding-inline: 0.75rem;
    gap: 0.75rem;
  }
  button:hover {
    color: var(--foreground);
    background: var(--card);
  }
  button[aria-selected='true'] {
    color: var(--primary);
    background: var(--accent);
    box-shadow: inset 0 -2px var(--primary);
    font-weight: 600;
  }
  .split button[aria-selected='true'] {
    box-shadow: inset 2px 0 var(--primary);
  }
  [role='tabpanel'] {
    padding: 1.25rem;
  }
  .split [role='tabpanel'] {
    padding: 1.375rem 1.625rem;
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
  @media (width < 28rem) {
    button {
      flex-direction: column;
      gap: 0.25rem;
      padding-block: 0.5rem;
      font-size: 0.75rem;
    }
  }
</style>
