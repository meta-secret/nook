<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    FirstRunKeyringStep,
    type FirstRunKeyring,
  } from '$lib/vault/first-run-keyring.svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { focusHeadingOnEntry } from './focus-after-render'

  let {
    vault,
    keyring,
    onReady,
  }: {
    vault: VaultState
    keyring: FirstRunKeyring
    onReady: () => Promise<void>
  } = $props()

  async function createPasskey(): Promise<void> {
    switch (await keyring.prepare(FirstRunKeyringStep.CreatePasskey)) {
      case true:
        await onReady()
        break
      case false:
        break
    }
  }
</script>

<p
  class="mb-3 text-sm text-muted-foreground"
  tabindex="-1"
  {@attach focusHeadingOnEntry}
>
  {vault.t(I18N_KEYS.WorkspaceSeparatePasskeyNotice)}
</p>
<Button
  variant="setup"
  class="w-full"
  disabled={vault.isVerifying}
  data-testid="separate-keyring-create-passkey"
  onclick={createPasskey}
>
  {#if vault.isVerifying}
    {vault.t(I18N_KEYS.DeviceProtectionAuthorizing)}
  {:else}
    {vault.t(I18N_KEYS.DeviceProtectionSetupAction)}
  {/if}
</Button>
