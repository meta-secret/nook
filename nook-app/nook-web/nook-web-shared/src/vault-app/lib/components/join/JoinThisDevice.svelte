<!--
The one place a new browser joins an existing identity: what happens in a
sentence and a small diagram, where to get the invite, and the form. An
invite link opened on this device arrives with its code filled in; only
the passphrase is left. Once submitted, the device signs itself in and the
identities hub lists the vaults it can open. An invite kept in iCloud asks
for the iCloud sign-in only when the join reaches it.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import { CheckCircle2, RefreshCw } from "@lucide/svelte";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import { Button } from "$lib/components/ui/button";
  import FirstRunBackLink from "$lib/components/login/FirstRunBackLink.svelte";
  import ICloudEnrollmentAuth from "$lib/components/login/ICloudEnrollmentAuth.svelte";
  import type { EnrollmentCodeUnlock } from "$lib/components/login/login-create-vault-chooser-contract";
  import type { VaultState } from "$lib/vault.svelte";
  import { IdentityJoinKind } from "$lib/vault/identity-control.svelte";
  import { JoinICloudSignIn } from "$lib/vault/state/ui.svelte";
  import DeviceSetupArchitecture from "$lib/components/login/DeviceSetupArchitecture.svelte";
  import InviteProviderKeys from "./InviteProviderKeys.svelte";
  import {
    InviteKeyRequests,
    type InviteKeyEntry,
  } from "$lib/vault/invite-join-keys";

  let {
    vault,
    isVerifying,
    code = "",
    onUseEnrollmentCode,
    onBack,
  }: {
    vault: VaultState;
    isVerifying: boolean;
    /** The code from an invite link opened on this device. */
    code?: string;
    onUseEnrollmentCode: (
      request: EnrollmentCodeUnlock,
    ) => void | Promise<void>;
    /** Absent when the invite link itself opened this screen. */
    onBack?: () => void;
  } = $props();

  let linkInput = $state("");
  let passphraseInput = $state("");
  /** What is typed for each provider whose key this device adds. */
  let keyEntries = $state<InviteKeyEntry[]>([]);
  $effect.pre(() => {
    const request = vault.inviteKeyRequest;
    untrack(() => {
      keyEntries = InviteKeyRequests.blankEntries(request);
    });
  });

  const linkReceived = $derived(Boolean(code));
  const joinCode = $derived(linkReceived ? code : linkInput.trim());
  const joined = $derived(
    vault.identityControl.join.kind === IdentityJoinKind.Joined,
  );

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (!joinCode || !passphraseInput.trim()) return;
    const request: EnrollmentCodeUnlock = {
      code: joinCode,
      password: passphraseInput,
      keys: $state.snapshot(keyEntries),
    };
    void onUseEnrollmentCode(request);
  }
</script>

<section
  class="mx-auto grid w-full max-w-[44rem] min-w-0 gap-4 py-4 sm:py-8"
  data-testid="join-this-device"
>
  {#if onBack}
    <FirstRunBackLink
      {vault}
      testId="join-back"
      disabled={isVerifying}
      {onBack}
    />
  {/if}

  <DeviceSetupArchitecture {vault} />
  <ol class="receiving-progress" aria-label={vault.t(I18N_KEYS.JoinTitle)}>
    <li class:reached={linkReceived || joined}>
      <span class="marker"
        >{#if linkReceived || joined}<CheckCircle2
            size={18}
            aria-hidden="true"
          />{:else}<span class="dot"></span>{/if}</span
      >
      <span
        {...linkReceived || joined
          ? { "data-testid": "join-link-received" }
          : {}}
        >{vault.t(
          linkReceived || joined
            ? I18N_KEYS.AddDeviceReceiverOpened
            : I18N_KEYS.JoinLinkLabel,
        )}</span
      >
    </li>
    <li class:reached={linkReceived || joined}>
      <span class="marker"
        >{#if joined}<CheckCircle2 size={18} aria-hidden="true" />{:else}<span
            class="dot"
          ></span>{/if}</span
      >
      <span
        >{vault.t(
          joined
            ? I18N_KEYS.AddDeviceReceiverJoined
            : I18N_KEYS.AddDeviceReceiverAccess,
        )}</span
      >
    </li>
  </ol>
  <section class="grid min-w-0 gap-4 bg-[var(--surface)] p-4 sm:p-6">
    <h2
      id="join-route-heading"
      tabindex="-1"
      class="text-xl font-semibold tracking-tight"
    >
      {vault.t(
        joined ? I18N_KEYS.AddDeviceReceiverJoined : I18N_KEYS.JoinTitle,
      )}
    </h2>
    {#if joined}
      <p role="status" data-testid="join-admitted">
        {vault.t(I18N_KEYS.AddDeviceReceiverOpenVault)}
      </p>
    {:else}
      <form class="grid gap-4" data-testid="join-form" onsubmit={submit}>
        {#if !linkReceived}
          <p class="text-sm text-pretty text-muted-foreground">
            {vault.t(I18N_KEYS.JoinInstruction)}
          </p>
          <div class="grid gap-1.5">
            <label
              for="join-link-input"
              class="text-sm font-medium text-foreground"
            >
              {vault.t(I18N_KEYS.JoinLinkLabel)}
            </label>
            <input
              id="join-link-input"
              type="text"
              class="h-10 w-full border border-border bg-card px-3 font-mono text-xs text-foreground outline-none placeholder:text-muted-foreground focus-visible:border-foreground/50 focus-visible:ring-2 focus-visible:ring-ring"
              placeholder={vault.t(I18N_KEYS.LoginPastePlaceholder)}
              autocomplete="off"
              bind:value={linkInput}
              data-testid="enrollment-code-input"
            />
          </div>
        {/if}
        <div class="grid gap-1.5">
          <label
            for="join-passphrase-input"
            class="text-sm font-medium text-foreground"
          >
            {vault.t(I18N_KEYS.JoinPassphraseLabel)}
          </label>
          <input
            id="join-passphrase-input"
            type="password"
            class="h-10 w-full border border-border bg-card px-3 text-sm text-foreground outline-none focus-visible:border-foreground/50 focus-visible:ring-2 focus-visible:ring-ring"
            bind:value={passphraseInput}
            autocomplete="one-time-code"
            data-testid="enrollment-password-input"
          />
        </div>
        {#if linkReceived}
          <p class="text-sm text-muted-foreground">
            {vault.t(I18N_KEYS.AddDeviceHandoffAccount)}
          </p>
        {/if}
        <InviteProviderKeys
          {vault}
          bind:entries={keyEntries}
          disabled={isVerifying}
        />
        {#if vault.joinICloudSignIn === JoinICloudSignIn.Needed}
          <ICloudEnrollmentAuth {vault} />
        {/if}
        <Button
          type="submit"
          class="h-10"
          disabled={isVerifying || !joinCode || !passphraseInput.trim()}
          data-testid="submit-enrollment-code-btn"
        >
          {#if isVerifying}
            <RefreshCw class="size-4 animate-spin" />
            {vault.t(I18N_KEYS.JoinSubmitting)}
          {:else}
            {vault.t(I18N_KEYS.JoinSubmit)}
          {/if}
        </Button>
      </form>
    {/if}
  </section>
</section>

<style>
  .receiving-progress {
    position: relative;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    list-style: none;
    padding: 0;
    margin: 0.5rem 0;
  }
  .receiving-progress::before {
    position: absolute;
    content: "";
    left: 25%;
    right: 25%;
    top: 1rem;
    border-top: 1px dashed var(--border);
  }
  .receiving-progress li {
    display: grid;
    justify-items: center;
    gap: 0.5rem;
    padding: 0 0.25rem;
    text-align: center;
    color: var(--muted-foreground);
    font-size: 0.875rem;
  }
  .receiving-progress .reached {
    color: var(--foreground);
  }
  .marker {
    position: relative;
    display: grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    background: var(--background);
    border: 1px solid var(--border);
    border-radius: 50%;
  }
  .dot {
    width: 0.4rem;
    height: 0.4rem;
    border-radius: 50%;
    border: 1px solid currentColor;
  }
</style>
