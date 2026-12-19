<!--
The keyring this browser uses, in one panel beside its card, as three
sub-panels from most to least prominent. First what keeps it replicated and
resilient: its sync providers, then its devices, each a section listing
them, then a dashed slot that adds the next. A device joins through a sync
provider, so until the keyring has a cloud one the devices slot is locked
and tagged with what comes first. Then the other management actions (its
vaults, this browser), then the details (sign-in keys). Each action says what it leads to; nothing hides behind a menu.
-->
<script lang="ts">
  import {
    KeyringKeyKind,
    NookKeyringLocalAccessKind,
    VaultCountMessage,
    vault_count_message_key,
  } from "$app-wasm";
  import { onMount, type Snippet } from "svelte";
  import { Button } from "$lib/components/ui/button";
  import {
    ChevronRight,
    Cloud,
    FolderKey,
    KeyRound,
    Lock,
    MonitorSmartphone,
    Plus,
    SlidersHorizontal,
    TriangleAlert,
  } from "@lucide/svelte";
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import {
    localizeProviderLabel,
    type StorageProvider,
  } from "$lib/auth/providers";
  import { ProviderSyncStatusView } from "$lib/auth/provider-sync-status";
  import { NookKeyringNextStep, type NookKeyringHealth } from "$app-wasm";
  import KeyringOrigin from "../provider-vaults/KeyringOrigin.svelte";
  import DeviceEvidence from "../provider-vaults/DeviceEvidence.svelte";
  import { CurrentDeviceName } from "$lib/components/settings/current-device-name";
  import { DeviceIdLabel } from "$lib/components/settings/device-id-label";
  import {
    DeviceJoinAvailability,
    DeviceJoinReadiness,
  } from "$lib/components/add-device/device-join-mounts";
  import type { VaultState } from "$lib/vault.svelte";
  import { WorkspaceSection } from "$lib/vault/state/ui.svelte";
  import { KeyringDirectoryLoadKind } from "$lib/components/devices-access/keyring-directory-view";
  import { KeyringCardLabels } from "$lib/components/keyrings/keyring-card-labels";

  let {
    vault,
    health,
    onOpen,
    onAddSyncProvider,
    onSetupCloud,
  }: {
    vault: VaultState;
    health: NookKeyringHealth;
    onOpen: (section: WorkspaceSection) => void;
    onAddSyncProvider: () => void;
    onSetupCloud?: () => void;
  } = $props();

  const control = $derived(vault.keyringControl);
  const members = $derived(
    control.snapshot === false ? [] : control.snapshot.members,
  );
  /** Each app that opens the keyring holds its own key; this browser
   * holds one even before the device list loads. Apps in one browser, as
   * the web app and its extension, are one device. */
  const keyCount = $derived(Math.max(members.length, 1));
  const deviceCount = $derived(
    Math.max(control.snapshot === false ? 0 : control.snapshot.deviceCount, 1),
  );
  const labels = $derived(new KeyringCardLabels(vault));
  const keyCountText = $derived(labels.keyCount(keyCount));
  /** The kind of key this browser holds for the keyring it uses, as Rust
   * reads it from the stored key; the generic heading until it loads. */
  const keyKind = $derived.by(() => {
    const directory = vault.keyringDirectory;
    if (directory.kind !== KeyringDirectoryLoadKind.Ready)
      return KeyringKeyKind.NotOnThisBrowser;
    const current = directory.view.keyrings.find(
      (entry) =>
        entry.localAccess === NookKeyringLocalAccessKind.CurrentBrowser,
    );
    return current ? current.keyKind : KeyringKeyKind.NotOnThisBrowser;
  });

  /** A device joins through a cloud sync provider: until the keyring has
   * one, adding a provider leads and adding a device waits. Unknown until
   * the providers load, so nothing locks early. */
  const needsCloud = $derived.by(() => {
    const request: ConstructorParameters<typeof DeviceJoinReadiness>[0] = {
      providers: vault.syncProviders,
      providersLoaded: vault.providersLoaded,
      replication: vault.vaultArchitecture.replication_type,
    };
    return (
      new DeviceJoinReadiness(request).availability ===
      DeviceJoinAvailability.NeedsCloud
    );
  });
  const devicesAtRisk = $derived(
    health.nextStep === NookKeyringNextStep.AddDevice,
  );
  const copiesAtRisk = $derived(
    health.nextStep === NookKeyringNextStep.AddSyncProvider ||
      health.nextStep === NookKeyringNextStep.AddCloudProvider ||
      vault.syncProviders.length === 0,
  );

  function memberName(
    ...[label, appId, current]: readonly [string, string, boolean]
  ): string {
    if (label.trim()) return label.trim();
    if (current) {
      const nameRequest: ConstructorParameters<typeof CurrentDeviceName>[0] = {
        t: vault.t,
      };
      return new CurrentDeviceName(nameRequest).text;
    }
    const idRequest: ConstructorParameters<typeof DeviceIdLabel>[0] = {
      value: appId,
      head: 6,
      tail: 4,
    };
    return vault.t(DeviceIdLabel.message(new DeviceIdLabel(idRequest).text));
  }

  function providerName(provider: StorageProvider): string {
    const labelRequest: Parameters<typeof localizeProviderLabel>[0] = {
      label: provider.label,
      t: vault.t,
    };
    return localizeProviderLabel(labelRequest);
  }

  function providerStatus(provider: StorageProvider): string {
    const statusRequest: ConstructorParameters<
      typeof ProviderSyncStatusView
    >[0] = {
      provider,
      locale: vault.locale,
      labels: {
        lastSynced: vault.t(I18N_KEYS.AuthStorageLastSynced),
        notSyncedYet: vault.t(I18N_KEYS.IdentityOverviewProviderConnected),
      },
    };
    return new ProviderSyncStatusView(statusRequest).text;
  }

  /** One device and the apps on it, each holding its own key. */
  type DeviceRow = {
    readonly name: string;
    readonly current: boolean;
    readonly apps: readonly string[];
  };

  /** One row per device, named after the app that brought it, with every
   * app on it when there are several: the web app and the extension it
   * added are two keys on one device. This browser counts as a device
   * before the device list loads; its name says so, so it carries no
   * "This device" tag. */
  const devices = $derived<readonly DeviceRow[]>(
    control.snapshot !== false && control.snapshot.devices.length > 0
      ? [
          // This device first, then the others in the order they joined.
          ...control.snapshot.devices.filter((device) => device.current),
          ...control.snapshot.devices.filter((device) => !device.current),
        ].map((device) => {
          const apps = device.apps.map((app) =>
            memberName(app.label, app.appId, app.isCurrentInstallation),
          );
          const [first] = apps;
          const row: DeviceRow = {
            name: first ? first : "",
            current: device.current,
            apps,
          };
          return row;
        })
      : [
          {
            name: vault.t(I18N_KEYS.IdentityOverviewThisBrowser),
            current: false,
            apps: [],
          },
        ],
  );

  function appCountText(count: number): string {
    const request: Parameters<typeof vault.t>[0] = {
      key: vault_count_message_key(VaultCountMessage.KeyringKeys, count),
      replacements: { count: String(count) },
    };
    return vault.t(request);
  }

  onMount(() => {
    void control.followOpenVault();
  });
  const deviceSummary = $derived<Parameters<typeof vault.t>[0]>({
    key: I18N_KEYS.WorkspaceDeviceSummary,
    replacements: { count: String(deviceCount) },
  });
</script>

{#snippet detailRow(
  testId: string,
  title: string,
  detail: string,
  risk: string,
  section: WorkspaceSection,
)}
  <li>
    <Button
      variant="vault-row"
      class="px-2 py-2.5"
      data-testid={testId}
      data-risk={risk ? "true" : "false"}
      onclick={() => onOpen(section)}
    >
      <span class="flex min-w-0 flex-1 flex-col">
        <span class="flex items-center gap-2 text-sm text-foreground">
          {title}
          {#if risk}
            <span class="nk-tag nk-tag-warning">
              <TriangleAlert class="size-3" aria-hidden="true" />
              {risk}
            </span>
          {/if}
        </span>
        <span class="truncate text-xs text-muted-foreground">{detail}</span>
      </span>
      <ChevronRight
        class="nk-action-arrow size-4"
        aria-hidden="true"
      />
    </Button>
  </li>
{/snippet}

{#snippet actionTile(
  testId: string,
  label: string,
  hint: string,
  icon: Snippet,
  onSelect: () => void,
)}
  <Button
    variant="plain"
    class="nk-keyring-menu-item nk-frame-tab nk-plate"
    data-testid={testId}
    onclick={onSelect}
  >
    <span class="nk-vault-icon" aria-hidden="true">{@render icon()}</span>
    <span class="flex min-w-0 flex-1 flex-col">
      <span class="wrap-anywhere text-sm font-medium text-foreground">{label}</span>
      <span class="wrap-anywhere text-xs text-muted-foreground">{hint}</span>
    </span>
    <ChevronRight
      class="size-4 flex-none stroke-[2.5]"
      aria-hidden="true"
    />
  </Button>
{/snippet}

{#snippet vaultsIcon()}<FolderKey class="size-4" />{/snippet}
{#snippet browserIcon()}<SlidersHorizontal class="size-4" />{/snippet}
{#snippet cloudIcon()}<Cloud class="size-4" aria-hidden="true" />{/snippet}
{#snippet deviceIcon()}<MonitorSmartphone
    class="size-4"
    aria-hidden="true"
  />{/snippet}

<!-- The one thing the panel most needs done: the panel's only primary
     button. It leads by contrast with the quiet slots and outline buttons
     around it, not by size. At most one shows at a time. -->
{#snippet leadAction(
  testId: string,
  label: string,
  icon: Snippet,
  onSelect: () => void,
)}
  <Button
    type="button"
    class="h-auto min-h-10 max-w-full justify-self-start whitespace-normal"
    data-lead="true"
    data-testid={testId}
    onclick={onSelect}
  >
    {@render icon()}
    {label}
  </Button>
{/snippet}

<div class="grid min-w-0 gap-6" data-testid="keyring-overview">
  <!-- Devices and sync: the raised panel that keeps the keyring replicated,
       as two ordered sections. A device joins through a sync provider, so
       providers come first and adding a device waits for one. -->
  <section
    class="nk-panel grid gap-5 p-4 sm:p-5"
    data-testid="keyring-panel-sync"
  >
    <h3 class="nk-subpanel-head nk-subpanel-head-accent">
      {vault.t(I18N_KEYS.IdentityOverviewResilienceHeading)}
    </h3>

    <div
      class="grid gap-2"
      data-state={copiesAtRisk ? "risk" : "ok"}
      data-testid="keyring-panel-providers"
    >
      <div class="flex flex-wrap items-center gap-2.5">
        <span
          class="flex min-w-min flex-1 flex-wrap items-center gap-2 text-sm font-medium text-foreground"
        >
          {vault.t(I18N_KEYS.IdentityOverviewProvidersHeading)}
          {#if copiesAtRisk}
            <span class="nk-tag nk-tag-warning">
              <TriangleAlert class="size-3" aria-hidden="true" />
              {vault.t(I18N_KEYS.IdentityOverviewRiskLocal)}
            </span>
          {/if}
        </span>
        {#if vault.syncProviders.length === 0 && needsCloud && onSetupCloud}
          <!-- The cloud lead below opens setup; with no provider rows to
               open, Manage is the way to every other provider type. -->
          <Button
            type="button"
            size="sm"
            variant="outline"
            class="shrink-0"
            data-testid="overview-open-sync"
            onclick={() => onOpen(WorkspaceSection.Sync)}
          >
            <SlidersHorizontal class="size-4" aria-hidden="true" />
            {vault.t(I18N_KEYS.WorkspaceManage)}
          </Button>
        {/if}
      </div>
      {#if vault.syncProviders.length > 0}
        <ul class="divide-y divide-border/60">
          {#each vault.syncProviders as provider (provider.id)}
            <li
              data-testid="keyring-panel-provider-{provider.provider.type}"
            >
              <Button
                variant="vault-row"
                data-testid="overview-open-sync"
                onclick={() => onOpen(WorkspaceSection.Sync)}
              >
                <span class="nk-vault-icon" aria-hidden="true">
                  <Cloud class="size-4" />
                </span>
                <span class="flex min-w-0 flex-1 flex-col">
                  <span class="truncate text-sm text-foreground"
                    >{providerName(provider)}</span
                  >
                  <span class="truncate text-xs text-muted-foreground"
                    >{providerStatus(provider)}</span
                  >
                </span>
                <ChevronRight class="nk-action-arrow size-4" aria-hidden="true" />
              </Button>
            </li>

          {/each}
        </ul>
      {/if}
      {#if needsCloud}
        <!-- Without a cloud provider nothing is kept outside this browser and
             no device can join: adding one is what the panel leads with. -->
        {@render leadAction(
          "keyring-action-add-sync",
          vault.t(I18N_KEYS.IdentityProtectionActionAddSync),
          cloudIcon,
          onSetupCloud || onAddSyncProvider,
        )}
      {:else}
        <!-- The place the next provider takes, as the card's add rows look. -->
        <Button
          variant="vault-row"
          class="nk-vault-row-add text-muted-foreground hover:text-foreground"
          data-lead="false"
          data-testid="keyring-action-add-sync"
          onclick={onAddSyncProvider}
        >
          <span class="nk-vault-icon" aria-hidden="true">
            <Cloud class="size-4" />
          </span>
          <span class="min-w-0 flex-1 truncate text-sm font-medium"
            >{vault.t(vault.syncProviders.length
              ? I18N_KEYS.IdentityProtectionActionAddAnotherSync
              : I18N_KEYS.AddDeviceCloudAction)}</span
          >
          <Plus class="size-4 flex-none" aria-hidden="true" />
        </Button>
      {/if}
    </div>

    <div class="border-t border-border/60"></div>

    <div
      class="grid gap-2"
      data-state={devicesAtRisk ? "risk" : "ok"}
      data-testid="keyring-panel-devices"
    >
      <div class="flex flex-wrap items-center gap-2.5">
        <span
          class="flex min-w-min flex-1 flex-wrap items-center gap-2 text-sm font-medium text-foreground"
        >
          {vault.t(deviceSummary)}
          {#if devicesAtRisk}
            <span class="nk-tag nk-tag-warning">
              <TriangleAlert class="size-3" aria-hidden="true" />
              {vault.t(I18N_KEYS.IdentityOverviewRiskOneDevice)}
            </span>
          {/if}
        </span>
      </div>
      <ul class="divide-y divide-border/60">
        {#each devices as device, index (index)}
          <li
            class="grid min-w-0 gap-1.5 py-1"
            data-testid="keyring-panel-device"
          >
            <Button
              variant="vault-row"
              data-testid="overview-open-devices"
              onclick={() => onOpen(WorkspaceSection.Devices)}
            >
              <span class="nk-vault-icon" aria-hidden="true">
                <MonitorSmartphone class="size-4" />
              </span>
              <span class="min-w-0 flex-1 truncate text-sm text-foreground"
                >{device.name}</span
              >
              {#if device.apps.length > 1}
                <span
                  class="nk-tag flex-none"
                  data-testid="keyring-panel-device-key-count"
                  >{appCountText(device.apps.length)}</span
                >
              {/if}
              {#if device.current}
                <span class="nk-tag flex-none"
                  >{vault.t(I18N_KEYS.JoinThisDevice)}</span
                >
              {/if}
              <ChevronRight class="nk-action-arrow size-4" aria-hidden="true" />
            </Button>
            {#if device.apps.length > 1}
              <!-- Several apps on one device: each is a key of its own. -->
              <ul
                class="grid min-w-0 gap-1 border-l border-border pl-3 ml-4"
                data-testid="keyring-panel-device-apps"
              >
                {#each device.apps as app, appIndex (appIndex)}
                  <li
                    class="flex min-w-0 items-center gap-2 text-xs text-muted-foreground"
                  >
                    <KeyRound class="size-3 flex-none" aria-hidden="true" />
                    <span class="min-w-0 truncate">{app}</span>
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
      {#if !needsCloud && devicesAtRisk}
        <!-- Synced but on one device: a second one is what the panel leads
             with now. -->
        {@render leadAction(
          "keyring-action-add-device",
          vault.t(I18N_KEYS.AddDeviceTitle),
          deviceIcon,
          () => onOpen(WorkspaceSection.AddDevice),
        )}
      {:else}
        <!-- The place the next device takes, quiet. A device joins through a
             cloud sync provider, so until there is one the slot is locked and
             its tag says what comes first; the action is the lead above. -->
        <Button
          variant="vault-row"
          class="nk-vault-row-add {needsCloud
            ? ''
            : 'text-muted-foreground hover:text-foreground'}"
          data-lead="false"
          data-testid="keyring-action-add-device"
          disabled={needsCloud}
          onclick={() => onOpen(WorkspaceSection.AddDevice)}
        >
          <span class="nk-vault-icon" aria-hidden="true">
            <MonitorSmartphone class="size-4" />
          </span>
          <span class="flex min-w-0 flex-1 flex-wrap items-center gap-x-3 gap-y-1">
            <span class="min-w-0 flex-auto text-sm font-medium"
              >{vault.t(I18N_KEYS.AddDeviceTitle)}</span
            >
            {#if needsCloud}
              <span class="nk-tag nk-tag-warning min-w-0">
                <Lock class="size-3 flex-none" aria-hidden="true" />
                <span class="whitespace-normal"
                  >{vault.t(I18N_KEYS.IdentityMenuAddDeviceNeedsCloud)}</span
                >
              </span>
            {:else}
              <Plus class="size-4 flex-none" aria-hidden="true" />
            {/if}
          </span>
        </Button>
      {/if}
    </div>
  </section>

  <!-- Manage: the keyring's other actions, each opening its page. -->
  <section
    class="nk-panel grid gap-4 p-4 sm:p-5"
    data-testid="keyring-panel-manage"
  >
    <h3 class="nk-subpanel-head">
      {vault.t(I18N_KEYS.WorkspaceManage)}
    </h3>
    <div class="grid gap-2 sm:grid-cols-2">
      {@render actionTile(
        "overview-open-vaults",
        vault.t(I18N_KEYS.WorkspaceSectionVaults),
        vault.t(I18N_KEYS.IdentityMenuVaultsHint),
        vaultsIcon,
        () => onOpen(WorkspaceSection.Vaults),
      )}
      {@render actionTile(
        "overview-browser-settings",
        vault.t(I18N_KEYS.IdentityMenuBrowser),
        vault.t(I18N_KEYS.IdentityMenuBrowserHint),
        browserIcon,
        () => onOpen(WorkspaceSection.Settings),
      )}
    </div>
  </section>

  <!-- Details: recessed below, what the keyring consists of. -->
  <section
    class="nk-subpanel-recessed grid gap-2 px-4 pt-4 pb-2 sm:px-5"
    data-testid="keyring-panel-details"
  >
    <h3 class="nk-subpanel-head">
      {vault.t(I18N_KEYS.IdentityOverviewDetailsHeading)}
    </h3>
    {#if control.snapshot && control.snapshot.creation.state === "Verified"}
      {@const creation = control.snapshot.creation}
      <KeyringOrigin {vault} site={creation.site} createdAt={creation.created_at} />
      <p class="wrap-anywhere text-xs text-muted-foreground">
        {vault.t(I18N_KEYS.ProviderVaultsCreatedBy)}
        <DeviceEvidence
          {vault}
          member={creation.creator}
          device={creation.creator_device}
        />
      </p>
    {/if}
    <ul class="divide-y divide-border/60">
      {@render detailRow(
        "overview-keys",
        labels.keyHeading(keyKind),
        keyCountText,
        "",
        WorkspaceSection.Keys,
      )}
    </ul>
  </section>
</div>
