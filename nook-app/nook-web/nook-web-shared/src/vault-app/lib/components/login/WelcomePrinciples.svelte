<script lang="ts">
  import { Fingerprint, LockKeyhole, MonitorSmartphone, TextCursorInput } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { PrincipleAccess } from './welcome-principles'

  let { vault, access }: { vault: VaultState; access: PrincipleAccess } = $props()
</script>

<div class="welcome-principles" data-testid="welcome-principles">
  {#if access === PrincipleAccess.Passkey}
    <div class="principle" data-testid="welcome-passwordless">
      <Fingerprint size={22} aria-hidden="true" />
      <div>
        <h2 id="passwordless-login-heading">{vault.t(I18N_KEYS.FirstRunPasswordlessLogin)}</h2>
        <p id="passwordless-login-hint">{vault.t(I18N_KEYS.FirstRunPasswordlessDescription)}</p>
      </div>
    </div>
  {:else if access === PrincipleAccess.DevicePassphrase}
    <!-- A device passphrase is five remembered words, so it is not described as passwordless. -->
    <div class="principle" data-testid="welcome-device-passphrase">
      <TextCursorInput size={22} aria-hidden="true" />
      <div>
        <h2>{vault.t(I18N_KEYS.DeviceProtectionDevicePassphraseTitle)}</h2>
        <p>{vault.t(I18N_KEYS.FirstRunDevicePassphraseHint)}</p>
      </div>
    </div>
  {/if}
  <div class="principle">
    <MonitorSmartphone size={22} aria-hidden="true" />
    <div>
      <h2>{vault.t(I18N_KEYS.FirstRunDeviceKeysTitle)}</h2>
      <p>{vault.t(I18N_KEYS.FirstRunDeviceKeysDescription)}</p>
    </div>
  </div>
  <div class="principle">
    <LockKeyhole size={22} aria-hidden="true" />
    <div>
      <h2>{vault.t(I18N_KEYS.FirstRunEncryptedSyncTitle)}</h2>
      <p>{vault.t(I18N_KEYS.FirstRunGuideFaqEncryption)}</p>
    </div>
  </div>
</div>

<style>
  .welcome-principles {
    display: grid;
    gap: 1rem;
    margin-top: 1.25rem;
    text-align: start;
  }
  .principle {
    display: grid;
    grid-template-columns: 1.375rem minmax(0, 1fr);
    gap: 0.75rem;
  }
  .principle > :global(svg) {
    color: var(--success);
  }
  .principle h2 {
    font-size: 1.0625rem;
    font-weight: 700;
    line-height: 1.3;
  }
  .principle p {
    margin-top: 0.25rem;
    color: var(--setup-quiet);
    font-size: 1rem;
    line-height: 1.4;
    text-wrap: pretty;
  }
</style>
