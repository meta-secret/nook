<!--
Creating another keyring, in the same guided shape as the first run: name
it, choose how to unlock it (the card shows what is being made), then offer
its first vault. It stands above the workspace and the locked screen, since
adopting the new keyring ends the current keyring's session midway.
-->
<script lang="ts">
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { err, ok } from "neverthrow";
  import { RefreshCw } from "@lucide/svelte";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import { NativeVaultStorageFailure } from "$lib/runtime/storage-failure";
  import { Button } from "$lib/components/ui/button";
  import DeviceProtectionGate from "$lib/components/DeviceProtectionGate.svelte";
  import { DeviceProtectionGateFrame } from "$lib/components/device-protection-gate-state";
  import { KeyringLifecycleMutationOutcome } from "$lib/components/devices-access-dashboard-state";
  import { KeyringSessionTransition } from "$lib/components/devices-access/keyring-session-transition";
  import FirstRunBackLink from "$lib/components/login/FirstRunBackLink.svelte";
  import StepProgress from "$lib/components/login/StepProgress.svelte";
  import FirstRunDiagram from "$lib/components/login/FirstRunDiagram.svelte";
  import {
    firstRunKeyDiagram,
    type FirstRunKeyDiagramRequest,
  } from "$lib/components/login/first-run-diagram";
  import type { VaultState } from "$lib/vault.svelte";
  import { WelcomeHeader } from "../app/welcome-header.svelte";
  import { MobileViewport } from "../mobile-shell/mobile-shell.svelte";
  import { NewKeyringStage, WorkspaceSection } from "$lib/vault/state/ui.svelte";
  import { untrack } from "svelte";
  import { KeyringJoinWaitKind } from "$lib/vault/keyring-join-wait";
  import { localKeyringAction, KeyringJoinActions } from "$lib/vault/keyring-plan-actions";
  import { GuidedKeyringJoinActions } from "$lib/vault/guided-keyring-join";
  import { FirstRunActions } from "$lib/vault/first-run";

  let { vault }: { vault: VaultState } = $props();

  const viewport = new MobileViewport();
  const header = WelcomeHeader.current();
  const menuEpoch = header?.newKeyringMenuEpoch;
  if (header) header.newKeyringMenuEpoch = false;

  function cancelName(): void {
    if (header && viewport.compact && menuEpoch === vault.sessionEpoch)
      header.returningAction = "mobile-keyring-create";
    close();
  }
  let choosingDevicePassphrase = $state(false);
  let nameInput = $state("");
  let vaultInput = $state("");
  let confirmedName = "";
  /** Rust holds a prepared keyring until its protection commits it. A join to
   * another keyring that waits for this keyring's key arrives prepared:
   * Rust staged it, and the key asks to join once it exists. */
  const joinWait = untrack(() => vault.keyringJoin);
  let creationPending = joinWait.kind === KeyringJoinWaitKind.NewKey;
  let protectionInFlight = false;
  let cancelRequested = false;

  const placeholderName = $derived(
    vault.t(I18N_KEYS.NewIdentityNamePlaceholder),
  );
  const firstVaultName = $derived(
    vault.t(I18N_KEYS.WorkspaceFirstIdentityVaultLabel),
  );
  const keyringName = $derived(
    vault.newKeyringName || nameInput.trim() || placeholderName,
  );
  const steps = $derived([
    vault.t(I18N_KEYS.NewIdentityStepName),
    vault.t(I18N_KEYS.NewIdentityStepKey),
  ]);
  const stepIndex = $derived(
    vault.newKeyring === NewKeyringStage.Name
      ? 0
      : vault.newKeyring === NewKeyringStage.Key
        ? 1
        : 2,
  );
  /** The passkey made here opens the keyring being named. */
  const keyDiagram = $derived.by(() => {
    const request: FirstRunKeyDiagramRequest = {
      vault,
      keyring: keyringName,
    };
    return firstRunKeyDiagram(request);
  });

  function withKeyring(key: string): string {
    const request: Parameters<typeof vault.t>[0] = {
      key,
      replacements: { identity: keyringName },
    };
    return vault.t(request);
  }

  function close(): void {
    vault.newKeyring = NewKeyringStage.Off;
    vault.newKeyringName = "";
  }

  async function prepare(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const label = nameInput.trim() || placeholderName;
    const prepared = await vault.enqueueStorage(async () => {
      const manager = vault.admitManager();
      if (manager.isErr()) return err(manager.error);
      try {
        await manager.value.begin_local_keyring_creation(label);
        return ok(KeyringLifecycleMutationOutcome.CreationPrepared);
      } catch (failure) {
        return err(new NativeVaultStorageFailure(failure));
      }
    });
    if (prepared.isErr()) {
      vault.errorMsg = vault.t(prepared.error.translationKey);
      return;
    }
    vault.dismissError();
    creationPending = true;
    cancelRequested = false;
    confirmedName = label;
    vault.newKeyringName = label;
    vault.newKeyring = NewKeyringStage.Key;
  }

  /** Drop the prepared keyring; waits for a passkey ceremony in flight. */
  async function cancelPrepared(): Promise<void> {
    if (!creationPending) return;
    if (protectionInFlight) {
      cancelRequested = true;
      return;
    }
    const manager = vault.admitManager();
    if (manager.isErr()) {
      vault.errorMsg = vault.t(manager.error.translationKey);
      return;
    }
    try {
      manager.value.cancel_local_keyring_creation();
      vault.deviceProtectionStatus =
        await manager.value.device_protection_status();
    } catch (failure) {
      vault.errorMsg = vault.t(
        new NativeVaultStorageFailure(failure).translationKey,
      );
      return;
    }
    creationPending = false;
    cancelRequested = false;
    vault.dismissError();
  }

  async function backToName(): Promise<void> {
    await cancelPrepared();
    // A join has no name to go back to: leaving its key leaves the join.
    if (vault.keyringJoin.kind === KeyringJoinWaitKind.NewKey) {
      new KeyringJoinActions(localKeyringAction(vault)).cancel();
      close();
      return;
    }
    choosingDevicePassphrase = false;
    nameInput = vault.newKeyringName;
    confirmedName = "";
    vault.newKeyringName = "";
    vault.newKeyring = NewKeyringStage.Name;
  }

  function protectionStarted(): void {
    protectionInFlight = true;
  }

  function protectionSettled(): void {
    protectionInFlight = false;
    if (cancelRequested) void cancelPrepared();
  }

  /** The device key committed the keyring: adopt it as this browser's own. */
  async function adopt(): Promise<void> {
    creationPending = false;
    new KeyringSessionTransition(vault).clearPriorKeyring();
    const providerLoad: Parameters<typeof vault.loadProviders>[0] = {
      ensureLocalRow: true,
    };
    const wait = vault.keyringJoin;
    if (
      wait.kind === KeyringJoinWaitKind.NewKey &&
      wait.join.guidedDraft &&
      wait.join.source.kind === "remote"
    ) {
      vault.keyringTransitionPending = false;
      const sending = new GuidedKeyringJoinActions(vault).begin(wait);
      close();
      await sending;
      return;
    }
    const name = wait.kind === KeyringJoinWaitKind.Idle ? confirmedName : "";
    if (name) {
      const named = await new FirstRunActions(vault).nameKeyring(name);
      if (named.isErr()) {
        vault.errorMsg = vault.t(named.error.translationKey);
        vault.keyringTransitionPending = false;
        close();
        return;
      }
    }
    const loaded = await vault.loadProviders(providerLoad);
    if (loaded.isErr()) {
      vault.keyringJoin = { kind: KeyringJoinWaitKind.Idle };
      vault.errorMsg = vault.t(loaded.error.translationKey);
      if (name) {
        vault.keyringTransitionPending = false;
        close();
      }
      return;
    }
    vault.applyActiveProviderCredentials();
    vault.keyringTransitionPending = false;
    switch (wait.kind) {
      case KeyringJoinWaitKind.Idle:
      case KeyringJoinWaitKind.Device:
        vault.newKeyring = NewKeyringStage.Ready;
        return;
      case KeyringJoinWaitKind.NewKey: {
        // The new key exists: it asks to join, and the flow ends there.
        const asked = await new KeyringJoinActions(localKeyringAction(vault)).resume(wait);
        close();
        if (asked.isErr()) vault.errorMsg = asked.error.message(vault);
      }
    }
  }

  async function createVault(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    await vault.createLocalVaultWithDeviceKeys(
      vaultInput.trim() || firstVaultName,
    );
    if (vault.errorMsg) return;
    if (viewport.compact && vault.isAuthenticated)
      vault.openSection(WorkspaceSection.Vault);
    close();
  }
</script>

{#if vault.newKeyring === NewKeyringStage.Name}
  <section
    class="mx-auto grid w-full max-w-md gap-7 py-10 sm:py-16"
    data-testid="new-keyring-name"
  >
    <FirstRunBackLink {vault} testId="new-keyring-cancel" onBack={cancelName} />
    <StepProgress {steps} current={stepIndex} />
    <header class="space-y-2 text-center">
      <h1
        class="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-foreground"
      >
        {vault.t(I18N_KEYS.NewIdentityTitle)}
      </h1>
      <p class="text-sm text-pretty text-muted-foreground">
        {vault.t(I18N_KEYS.NewIdentitySubtitle)}
      </p>
      <p
        id="new-keyring-name-visibility"
        class="text-sm text-pretty text-muted-foreground"
      >
        {vault.t(I18N_KEYS.FirstRunNameBody)}
      </p>
    </header>
    <form class="flex flex-col gap-2 sm:flex-row" onsubmit={prepare}>
      <Label variant="sr-only" for="new-keyring-name-input">
        {vault.t(I18N_KEYS.NewIdentityNameLabel)}
      </Label>
      <Input
        id="new-keyring-name-input"
        type="text"
        variant="compact"
        class="h-11 placeholder:text-muted-foreground sm:h-10 sm:flex-1"
        placeholder={placeholderName}
        maxlength={64}
        autocomplete="off"
        aria-describedby="new-keyring-name-visibility"
        bind:value={nameInput}
        data-testid="new-keyring-name-input"
      />
      <Button
        type="submit"
        class="h-11 shrink-0 sm:h-10"
        disabled={vault.isVerifying}
        data-testid="new-keyring-continue"
      >
        {vault.t(I18N_KEYS.NewIdentityContinue)}
      </Button>
    </form>
  </section>
{:else if vault.newKeyring === NewKeyringStage.Key}
  <section
    class="mx-auto grid w-full max-w-md gap-6 py-6 sm:py-10"
    data-testid="new-keyring-key"
  >
    <div class="grid gap-4">
      <FirstRunBackLink
        {vault}
        testId="new-keyring-back"
        disabled={vault.isVerifying}
        onBack={() => void backToName()}
      />
      <StepProgress {steps} current={stepIndex} />
    </div>
    <div class="space-y-2 text-center">
      <h1
        class="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-foreground"
      >
        {withKeyring(I18N_KEYS.NewIdentityKeyTitle)}
      </h1>
      {#if !choosingDevicePassphrase}
        <p class="text-sm text-pretty text-muted-foreground">
          {vault.t(I18N_KEYS.NewIdentityKeyBody)}
        </p>
      {/if}
    </div>
    {#if !choosingDevicePassphrase}
      <FirstRunDiagram diagram={keyDiagram} />
    {/if}
    <DeviceProtectionGate
      {vault}
      frame={DeviceProtectionGateFrame.Embedded}
      bind:choosingDevicePassphrase
      creationOnly={true}
      initializeSession={false}
      recoveryAppId=""
      onBeforeProtectionAction={protectionStarted}
      onProtectionActionSettled={protectionSettled}
      onProtectionReady={() => void adopt()}
    />
  </section>
{:else if vault.newKeyring === NewKeyringStage.Ready}
  <section
    class="mx-auto grid w-full max-w-md gap-7 py-10 sm:py-16"
    data-testid="new-keyring-ready"
  >
    <StepProgress {steps} current={stepIndex} />
    <header class="space-y-2 text-center">
      <h1
        class="text-[1.75rem] leading-tight font-semibold tracking-[-0.02em] text-foreground"
      >
        {withKeyring(I18N_KEYS.NewIdentityReadyTitle)}
      </h1>
      <p class="text-sm text-pretty text-muted-foreground">
        {vault.t(I18N_KEYS.NewIdentityReadyBody)}
      </p>
    </header>
    <form class="flex flex-col gap-2 sm:flex-row" onsubmit={createVault}>
      <Label variant="sr-only" for="new-keyring-vault-input">
        {vault.t(I18N_KEYS.NewIdentityVaultLabel)}
      </Label>
      <Input
        id="new-keyring-vault-input"
        type="text"
        variant="compact"
        class="h-11 placeholder:text-muted-foreground sm:h-10 sm:flex-1"
        placeholder={firstVaultName}
        maxlength={64}
        autocomplete="off"
        bind:value={vaultInput}
        data-testid="new-keyring-vault-input"
      />
      <Button
        type="submit"
        class="h-11 shrink-0 sm:h-10"
        disabled={vault.isVerifying || vault.isInitializing}
        data-testid="new-keyring-create-vault"
      >
        {#if vault.isVerifying || vault.isInitializing}
          <RefreshCw class="size-4 animate-spin" />
        {/if}
        {vault.t(I18N_KEYS.NewIdentityCreateVault)}
      </Button>
    </form>
    <div class="flex justify-center">
      <Button
        variant="muted-link"
        class="text-sm"
        data-testid="new-keyring-later"
        onclick={close}
      >
        {vault.t(I18N_KEYS.NewIdentityLater)}
      </Button>
    </div>
  </section>
{/if}

{#if vault.errorMsg}
  <p
    class="nk-banner nk-banner-warning mx-auto max-w-md px-4 py-3 text-sm text-foreground"
    role="alert"
    data-testid="new-keyring-error"
  >
    {vault.errorMsg}
  </p>
{/if}
