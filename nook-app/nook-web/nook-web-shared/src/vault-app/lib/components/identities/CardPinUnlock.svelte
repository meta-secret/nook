<!--
PIN unlock on a locked identity card. An identity whose key on this browser
is a PIN (passkeys were unavailable when it was made) unlocks here instead of
with a passkey ceremony. The prompt takes the vault panel's place, so a wrong
PIN and this browser's PIN recovery show here too.
-->
<script lang="ts">
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { RefreshCw } from "@lucide/svelte";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import { Button } from "$lib/components/ui/button";
  import DeviceRecoveryAction from "$lib/components/DeviceRecoveryAction.svelte";
  import {
    DeviceRecoveryKind,
    DeviceRecoveryOffer,
    type DeviceRecoveryRequest,
  } from "$lib/components/device-recovery";
  import type { VaultState } from "$lib/vault.svelte";

  let {
    vault,
    isVerifying,
    guided = false,
    onUnlock,
    onCancel,
  }: {
    vault: VaultState;
    isVerifying: boolean;
    guided?: boolean;
    onUnlock: (pin: string) => void | Promise<void>;
    onCancel: () => void;
  } = $props();

  let pin = $state("");

  /** Why the last PIN did not unlock this browser's key. */
  const unlockError = $derived(isVerifying ? "" : vault.errorMsg);
  const recovery = $derived.by(() => {
    const request: DeviceRecoveryRequest = {
      status: vault.deviceProtectionStatus,
      unlockFailed: Boolean(unlockError),
    };
    return new DeviceRecoveryOffer(request).kind;
  });

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!pin) return;
    const entered = pin;
    pin = "";
    void onUnlock(entered);
  }

  function cancel(): void {
    pin = "";
    onCancel();
  }
</script>

<form class:guided class="grid min-w-0 gap-2" data-testid="card-pin-unlock" onsubmit={submit}>
  <Label variant="caption" for="card-pin-input">
    {vault.t(I18N_KEYS.DeviceProtectionPinLabel)}
  </Label>
  <div class="controls flex gap-2">
    <Input
      id="card-pin-input"
      type="password"
      variant="compact"
      class="flex-1"
      autocomplete="current-password"
      bind:value={pin}
      disabled={isVerifying}
      data-testid="card-pin-input"
    />
    <Button
      type="submit"
      size="sm"
      variant={guided ? "ghost" : "default"}
      class={guided ? "device-setup-primary" : "h-auto min-h-9 whitespace-normal"}
      disabled={isVerifying || !pin}
      data-testid="card-pin-submit"
    >
      {#if isVerifying}
        <RefreshCw class="size-3.5 animate-spin" />
      {/if}
      {vault.t(guided && isVerifying ? I18N_KEYS.LoginUnlocking : I18N_KEYS.DeviceProtectionPinUnlockAction)}
    </Button>
  </div>
  <Button
    variant="plain"
    class="justify-self-start text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
    disabled={isVerifying}
    onclick={cancel}
  >
    {vault.t(I18N_KEYS.CommonCancel)}
  </Button>
  {#if unlockError}
    <p
      class="text-sm text-pretty text-destructive"
      role="alert"
      data-testid="card-pin-error"
    >
      {unlockError}
    </p>
  {/if}
  {#if recovery !== DeviceRecoveryKind.None}
    <DeviceRecoveryAction
      {vault}
      kind={recovery}
      recoveryAppId={vault.deviceId}
    />
  {/if}
</form>

<style>
  form:not(.guided) { container-type: inline-size; }
  @container (width < 30rem) {
    form:not(.guided) .controls { display: grid; grid-template-columns: minmax(0, 1fr); }
    form:not(.guided) :global(input) { height: 44px; }
  }
  .guided :global(input) { min-height: 44px; }
  .guided > :global(button) { min-height: 44px; }
  .guided :global(.device-setup-primary) { width: auto; }
</style>
