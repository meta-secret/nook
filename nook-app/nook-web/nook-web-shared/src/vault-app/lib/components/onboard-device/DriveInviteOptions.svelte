<script lang="ts">
  import {
    ChevronDown,
    Info,
    LockKeyhole,
    Plus,
    QrCode,
    UserPlus,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { GoogleAccountHint } from '$lib/auth/google/oauth'
  import type { GoogleDriveProvider } from '$lib/auth/providers'
  import { Label } from '$lib/components/ui/label'
  import DriveInviteIdentity from './DriveInviteIdentity.svelte'
  import { DriveInviteMode } from './invite-row-state'
  import { Button } from '$lib/components/ui/button'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    driveMounts,
    disabled,
    isGenerating,
    localError,
    issueDrive,
    chooseLink,
  }: {
    vault: VaultState
    driveMounts: { id: string; provider: GoogleDriveProvider }[]
    disabled: boolean
    isGenerating: boolean
    localError: string
    issueDrive: (id: string) => Promise<void>
    chooseLink: (choice: DriveInviteMode) => void
  } = $props()

  const panelId = $props.id()
  const replacement = $derived(vault.t(I18N_KEYS.AddDeviceDriveReplacement))
  let selectedId = $state('')
  const selected = $derived(
    driveMounts.length === 1
      ? driveMounts[0]
      : driveMounts.find((mount) => mount.id === selectedId),
  )
  const account = $derived(
    selected && GoogleAccountHint.of(selected.provider.account),
  )
</script>

<div
  class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3"
  data-testid="drive-invite-options"
>
  <fieldset class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-2" {disabled}>
    <legend
      class="mb-2 flex items-center gap-1.5 text-xs font-medium text-muted-foreground"
    >
      <LockKeyhole size={14} aria-hidden="true" />
      {vault.t(I18N_KEYS.AddDeviceDriveBadge)}
    </legend>
    {#each driveMounts as { id, provider } (id)}
      {@const email = GoogleAccountHint.of(provider.account)}
      {#if !email}
        <p class="text-sm text-muted-foreground" role="status">
          {vault.t(I18N_KEYS.AuthorizedAccountsSignInRequired)}
        </p>
      {:else if driveMounts.length === 1}
        <div
          id="{panelId}-selected"
          class="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 border-l-2 border-primary bg-accent px-3 py-3"
        >
          <DriveInviteIdentity {email} />
        </div>
      {:else}
        <Label
          variant="plain"
          class="flex min-h-11 min-w-0 cursor-pointer items-center gap-3 border border-border px-3 py-2 hover:border-foreground has-checked:border-primary has-checked:bg-accent has-focus-visible:outline-2 has-focus-visible:outline-primary"
        >
          <input
            type="radio"
            name="{panelId}-account"
            value={id}
            bind:group={selectedId}
            class="size-4 shrink-0 accent-primary"
          />
          <span
            {...selectedId === id ? { id: panelId + '-selected' } : {}}
            class="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1"
          >
            <DriveInviteIdentity {email} />
          </span>
        </Label>
      {/if}
    {/each}
    <Button
      type="button"
      class="device-setup-primary min-h-11"
      data-testid="drive-add-my-device"
      aria-describedby={account
        ? `${panelId}-selected ${panelId}-replacement`
        : `${panelId}-replacement`}
      disabled={disabled || !account}
      onclick={() => selected && account && issueDrive(selected.id)}
    >
      <Plus size={16} aria-hidden="true" />
      {vault.t(I18N_KEYS.AddDeviceMyDevice)}
    </Button>
  </fieldset>
  {#if isGenerating}
    <p role="status">{vault.t(I18N_KEYS.OnboardDeviceGenerating)}</p>
  {/if}
  {#if localError}
    <p
      role="alert"
      class="text-sm text-destructive"
      data-testid="onboard-error"
    >
      {localError}
    </p>
  {/if}
  <div
    class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,12rem),1fr))] gap-2"
  >
    <Button
      type="button"
      variant="outline"
      class="h-auto min-h-11 whitespace-normal"
      data-testid="drive-share-person"
      {disabled}
      onclick={() => chooseLink(DriveInviteMode.Share)}
    >
      <UserPlus size={16} aria-hidden="true" />
      {vault.t(I18N_KEYS.AddDeviceSharePerson)}
    </Button>
    <Button
      type="button"
      variant="outline"
      class="h-auto min-h-11 whitespace-normal"
      data-testid="drive-other-ways"
      {disabled}
      onclick={() => chooseLink(DriveInviteMode.Manual)}
    >
      <QrCode size={16} aria-hidden="true" />
      {vault.t(I18N_KEYS.AddDeviceOtherWays)}
    </Button>
  </div>
  <details class="group text-xs text-muted-foreground">
    <summary
      class="flex min-h-11 cursor-pointer list-none items-center gap-2 hover:text-foreground focus-visible:outline-2 focus-visible:outline-primary [&::-webkit-details-marker]:hidden"
    >
      <Info size={15} class="shrink-0" aria-hidden="true" />
      {vault.t(I18N_KEYS.AddDeviceDriveLimit)}
      <ChevronDown
        size={15}
        class="shrink-0 group-open:rotate-180"
        aria-hidden="true"
      />
    </summary>
    <div aria-hidden="true" class="pl-6 leading-relaxed">{replacement}</div>
  </details>
  <!-- Chromium excludes descendants of collapsed details from the button's
       description. Keep one accessible copy in the same reading order. -->
  <span id="{panelId}-replacement" class="sr-only">{replacement}</span>
</div>
