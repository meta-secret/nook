<!--
Keyring Devices page: the devices that open this keyring. It reports;
adding a device is in Manage on the card. Upgrade notices sit above when the
keyring needs one, then devices asking to join the keyring and devices
asking to open the open vault above the list.
-->
<script lang="ts">
  import { VaultCountMessage, vault_count_message_key } from "$app-wasm";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import { onMount, type ComponentProps } from "svelte";
  import { RefreshCw, TriangleAlert } from "@lucide/svelte";
  import ManageSection from "$lib/components/settings/ManageSection.svelte";
  import VaultDevicesCard from "$lib/components/settings/VaultDevicesCard.svelte";
  import { Button } from "$lib/components/ui/button";
  import { StatusTag, StatusTone } from "$lib/components/ui/status-tag";
  import type { VaultState } from "$lib/vault.svelte";
  import { VaultType } from "$lib/vault/architecture-model";
  import KeyringJoinRequests from "./KeyringJoinRequests.svelte";
  import KeyringStandingNotices from "./KeyringStandingNotices.svelte";
  import VaultAccessRequests from "./VaultAccessRequests.svelte";
  import { KeyringStandingPresentation } from "./keyring-standing";

  type VaultDevicesCardProps = ComponentProps<typeof VaultDevicesCard>;

  let {
    vault,
  }: {
    vault: VaultState;
  } = $props();

  const control = $derived(vault.keyringControl);
  const snapshot = $derived(control.snapshot);
  const standing = $derived(new KeyringStandingPresentation(snapshot));
  const members = $derived(snapshot === false ? [] : snapshot.members);
  /** Apps in one browser, as the web app and its extension, are one device. */
  const deviceCount = $derived(snapshot === false ? 0 : snapshot.deviceCount);
  const joinRequests = $derived(
    snapshot === false ? [] : snapshot.joinRequests,
  );
  const isBusy = $derived(control.busy || vault.isSaving || vault.isVerifying);
  const isSentinelVault = $derived(
    vault.vaultArchitecture.vault_type === VaultType.Sentinel,
  );

  function reportFailure(translationKey: Parameters<typeof vault.t>[0]) {
    vault.errorMsg = vault.t(translationKey);
  }

  onMount(() => {
    void control.followOpenVault().then((refreshed) => {
      if (refreshed.isErr()) reportFailure(refreshed.error.translationKey);
    });
  });
  const deviceQuantity = $derived<Parameters<typeof vault.t>[0]>({
    key: vault_count_message_key(VaultCountMessage.Devices, deviceCount),
    replacements: { count: String(deviceCount) },
  });
</script>

<div class="grid min-w-0 grid-cols-1 gap-6" data-testid="vault-devices-panel">
  <KeyringStandingNotices {vault} />

  {#if standing.isMember() && deviceCount <= 1}
    <p
      class="nk-banner nk-banner-warning flex items-start gap-2 px-4 py-3 text-sm text-pretty text-foreground"
      role="note"
      data-testid="single-device-warning"
    >
      <TriangleAlert
        class="mt-0.5 size-4 shrink-0 text-warning"
        aria-hidden="true"
      />
      {vault.t(
        isSentinelVault
          ? I18N_KEYS.DevicesCardSentinelSingleDeviceWarning
          : I18N_KEYS.AddDeviceSingleDevice,
      )}
    </p>
  {/if}

  {#if joinRequests.length > 0}
    <KeyringJoinRequests {vault} requests={joinRequests} {isBusy} />
  {/if}

  {#if vault.pendingJoins.length > 0}
    <VaultAccessRequests {vault} {isBusy} />
  {/if}

  <ManageSection
    compact
    title={vault.t(I18N_KEYS.WorkspaceSectionDevices)}
    subtitle={vault.t(I18N_KEYS.IdentityControlMembersDescription)}
    testId="vault-devices-section"
  >
    {#snippet badge()}
      <div class="flex items-center gap-2">
        <StatusTag
          tone={deviceCount > 0 ? StatusTone.Success : StatusTone.Neutral}
          label={vault.t(deviceQuantity)}
          testId="vault-devices-status"
        />
        <Button
          type="button"
          size="sm"
          class="size-11"
          variant="outline"
          disabled={isBusy}
          data-testid="keyring-sync-now-btn"
          aria-label={vault.t(I18N_KEYS.IdentityControlSyncNow)}
          onclick={() =>
            void control.syncWithMounts().then((synced) => {
              if (synced.isErr()) reportFailure(synced.error.translationKey);
            })}
        >
          <RefreshCw class="size-3.5 {control.busy ? 'animate-spin' : ''}" />
        </Button>
      </div>
    {/snippet}
    <VaultDevicesCard
      {vault}
      {members}
      {isBusy}
      onRenameApp={(
        renameRequest: Parameters<VaultDevicesCardProps["onRenameApp"]>[0],
      ) => control.rename(renameRequest)}
      onRevokeApp={(
        appId: Parameters<VaultDevicesCardProps["onRevokeApp"]>[0],
      ) => control.revoke(appId)}
    />
  </ManageSection>

</div>
