<script lang="ts">
  import { Label } from '$lib/components/ui/label'
  import { Textarea } from '$lib/components/ui/textarea'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { untrack } from 'svelte'
  import { Copy, KeyRound, RefreshCw, Users } from '@lucide/svelte'
  import EnrollmentQrCode from '$lib/components/EnrollmentQrCode.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Select from '$lib/components/ui/select'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    GenesisDeliverySelectionKind,
    type GenesisDeliverySelection,
  } from './sentinel-unlock-participant-state'
  import { SentinelUnlockActions } from '$lib/vault/sentinel-unlock'

  let {
    vault,
    disabled = false,
    expanded = false,
    showWhenEmpty = false,
  }: {
    vault: VaultState
    disabled?: boolean
    expanded?: boolean
    showWhenEmpty?: boolean
  } = $props()

  let actionBusy = $state(false)
  let automaticScanStarted = $state(false)
  let loaded = $state(false)
  let open = $state(false)
  let selectedDelivery = $state<GenesisDeliverySelection>({
    kind: GenesisDeliverySelectionKind.NotSelected,
  })
  let request = $state('')
  let response = $state('')
  let copied = $state(false)
  let deliveryRefreshInFlight = false

  function selectDelivery(value: string): void {
    selectedDelivery =
      value === GenesisDeliverySelectionKind.NotSelected
        ? { kind: GenesisDeliverySelectionKind.NotSelected }
        : { kind: GenesisDeliverySelectionKind.Selected, storeId: value }
  }

  enum DeliveryRefreshOrigin {
    Automatic = 'automatic',
    Requested = 'requested',
  }

  const visible = $derived(
    showWhenEmpty || (loaded && vault.sentinelStoredDeliveries.length > 0),
  )
  const selectedSummary = $derived(
    vault.sentinelStoredDeliveries.find(
      (delivery) =>
        selectedDelivery.kind === GenesisDeliverySelectionKind.Selected &&
        delivery.storeId === selectedDelivery.storeId,
    ),
  )

  $effect(() => {
    if (expanded) open = true
  })

  $effect(() => {
    if (
      automaticScanStarted ||
      !expanded ||
      !vault.deviceProtectionReady ||
      vault.isInitializing ||
      vault.isVerifying ||
      vault.isSyncActivityVisible
    )
      return
    automaticScanStarted = true
    untrack(() => void refreshDeliveries(DeliveryRefreshOrigin.Automatic))
  })

  async function refreshDeliveries(
    origin: DeliveryRefreshOrigin = DeliveryRefreshOrigin.Requested,
  ) {
    if (deliveryRefreshInFlight) return
    deliveryRefreshInFlight = true
    try {
      if (origin === DeliveryRefreshOrigin.Automatic) {
        await vault.waitForStorageChain()
        if (!expanded || vault.isSyncActivityVisible) {
          automaticScanStarted = false
          return
        }
      }
      const listed = await new SentinelUnlockActions(
        vault,
      ).listSentinelStoredDeliveries()
      if (listed.isErr()) {
        vault.errorMsg = vault.t(listed.error.translationKey)
        return
      }
      const deliveries = listed.value
      if (selectedDelivery.kind !== GenesisDeliverySelectionKind.Selected) {
        const firstDelivery = deliveries[0]
        selectedDelivery = firstDelivery
          ? {
              kind: GenesisDeliverySelectionKind.Selected,
              storeId: firstDelivery.storeId,
            }
          : { kind: GenesisDeliverySelectionKind.NotSelected }
        return
      }
      const selectedStoreId = selectedDelivery.storeId
      if (
        !deliveries.some((delivery) => delivery.storeId === selectedStoreId)
      ) {
        const firstDelivery = deliveries[0]
        selectedDelivery = firstDelivery
          ? {
              kind: GenesisDeliverySelectionKind.Selected,
              storeId: firstDelivery.storeId,
            }
          : { kind: GenesisDeliverySelectionKind.NotSelected }
      }
    } finally {
      deliveryRefreshInFlight = false
      loaded = true
    }
  }

  async function createResponse() {
    const storeId =
      selectedDelivery.kind === GenesisDeliverySelectionKind.Selected
        ? selectedDelivery.storeId.trim()
        : ''
    const payload = request.trim()
    if (!storeId || !payload || actionBusy) return
    actionBusy = true
    vault.errorMsg = ''
    try {
      const responseRequest: Parameters<
        SentinelUnlockActions['createSentinelUnlockResponse']
      >[0] = {
        storeId,
        request: payload,
      }
      const created = await new SentinelUnlockActions(
        vault,
      ).createSentinelUnlockResponse(responseRequest)
      if (created.isErr()) {
        vault.errorMsg = vault.t(created.error.translationKey)
        return
      }
      response = created.value
    } finally {
      actionBusy = false
    }
  }

  async function copyResponse() {
    if (!response.trim()) return
    try {
      await navigator.clipboard.writeText(response)
      copied = true
      setTimeout(() => (copied = false), 1500)
    } catch {
      vault.errorMsg = vault.t(
        I18N_KEYS.ArchitectureModesSentinelCeremonyCopyFailed,
      )
    }
  }
</script>

{#if visible}
  <div class="space-y-3" data-testid="sentinel-unlock-participant-helper">
    <Button
      variant="plain"
      class="flex w-full items-center justify-between gap-3 rounded-[var(--button-radius-compact)] px-1 py-1 text-left text-sm font-medium text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
      data-testid="sentinel-unlock-participant-toggle"
      aria-expanded={open}
      {disabled}
      onclick={() => {
        open = !open
        if (open) void refreshDeliveries()
      }}
    >
      <span class="flex items-center gap-2">
        <Users class="size-4 text-primary" />
        {vault.t(I18N_KEYS.ArchitectureModesSentinelUnlockHelpTitle)}
      </span>
      <span class="text-xs text-muted-foreground">{open ? '−' : '+'}</span>
    </Button>

    {#if open}
      <div
        class="space-y-4 rounded-md border border-border/60 bg-background/40 p-3"
      >
        <p class="text-sm leading-snug text-pretty text-muted-foreground">
          {vault.t(I18N_KEYS.ArchitectureModesSentinelUnlockHelpDescription)}
        </p>

        {#if !loaded}
          <div
            class="flex items-center gap-2 text-sm text-muted-foreground"
            role="status"
          >
            <RefreshCw class="size-4 animate-spin" />
            {vault.t(I18N_KEYS.CommonLoading)}
          </div>
        {:else if vault.sentinelStoredDeliveries.length === 0}
          <p
            class="rounded-md border border-border/60 bg-muted/20 px-3 py-2 text-sm text-muted-foreground"
            data-testid="sentinel-unlock-no-deliveries"
          >
            {vault.t(I18N_KEYS.ArchitectureModesSentinelUnlockNoDeliveries)}
          </p>
        {:else}
          <div class="space-y-2">
            <Label variant="caption" for="sentinel-delivery-select">
              {vault.t(I18N_KEYS.ArchitectureModesSentinelUnlockDeliveryLabel)}
            </Label>
            <Select.Root
              type="single"
              value={selectedDelivery.kind ===
              GenesisDeliverySelectionKind.Selected
                ? selectedDelivery.storeId
                : GenesisDeliverySelectionKind.NotSelected}
              onValueChange={selectDelivery}
            >
              <Select.Trigger
                id="sentinel-delivery-select"
                class="h-10 w-full bg-background px-3"
                data-testid="sentinel-unlock-delivery-select"
              >
                {((
                  ...[
                    v = vault.t(
                      I18N_KEYS.ArchitectureModesSentinelUnlockDeliveryPlaceholder,
                    ),
                  ]
                ) => v)(selectedSummary?.storeId)}
              </Select.Trigger>
              <Select.Content portalProps={{ disabled: true }}>
                {#each vault.sentinelStoredDeliveries as delivery (delivery.storeId)}
                  <Select.Item
                    value={delivery.storeId}
                    data-testid={`sentinel-unlock-delivery-${delivery.storeId}`}
                  >
                    {delivery.storeId} · {delivery.threshold}/{delivery.participantCount}
                  </Select.Item>
                {/each}
              </Select.Content>
            </Select.Root>
          </div>

          <div class="space-y-2">
            <Label
              variant="caption"
              class="tracking-wide text-muted-foreground uppercase"
              for="sentinel-participant-request"
            >
              {vault.t(I18N_KEYS.ArchitectureModesSentinelUnlockPasteRequest)}
            </Label>
            <Textarea
              variant="code"
              id="sentinel-participant-request"
              class="min-h-24 rounded-lg leading-snug text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
              data-testid="sentinel-unlock-participant-request-input"
              placeholder={vault.t(
                I18N_KEYS.ArchitectureModesSentinelUnlockPasteRequestPlaceholder,
              )}
              disabled={disabled || actionBusy}
              bind:value={request}
            />
            <Button
              type="button"
              variant="outline"
              data-testid="sentinel-unlock-create-response-btn"
              disabled={disabled ||
                actionBusy ||
                selectedDelivery.kind !==
                  GenesisDeliverySelectionKind.Selected ||
                !request.trim()}
              onclick={() => void createResponse()}
            >
              {#if actionBusy}
                <RefreshCw class="size-4 animate-spin" />
              {:else}
                <KeyRound class="size-4" />
              {/if}
              {vault.t(I18N_KEYS.ArchitectureModesSentinelUnlockCreateResponse)}
            </Button>
          </div>

          {#if response}
            <div
              class="grid gap-4 border-t border-border/60 pt-4 md:grid-cols-[minmax(180px,240px)_1fr]"
              data-testid="sentinel-unlock-generated-response"
            >
              <EnrollmentQrCode
                enrollmentLink={response}
                fallbackLabel={vault.t(I18N_KEYS.LoginSentinelQrTooLong)}
                loadingLabel={vault.t(
                  I18N_KEYS.ArchitectureModesSentinelUnlockQrLoading,
                )}
              />
              <div class="min-w-0 space-y-2">
                <Label
                  variant="caption"
                  class="tracking-wide text-muted-foreground uppercase"
                  for="sentinel-participant-response"
                >
                  {vault.t(
                    I18N_KEYS.ArchitectureModesSentinelUnlockGeneratedResponse,
                  )}
                </Label>
                <Textarea
                  variant="code"
                  id="sentinel-participant-response"
                  class="min-h-28 rounded-lg leading-snug text-foreground"
                  readonly
                  data-testid="sentinel-unlock-generated-response-output"
                  value={response}
                />
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  data-testid="sentinel-unlock-copy-response-btn"
                  onclick={() => void copyResponse()}
                >
                  <Copy class="size-4" />
                  {copied
                    ? vault.t(I18N_KEYS.ArchitectureModesSentinelCeremonyCopied)
                    : vault.t(
                        I18N_KEYS.ArchitectureModesSentinelUnlockCopyResponse,
                      )}
                </Button>
              </div>
            </div>
          {/if}
        {/if}
      </div>
    {/if}
  </div>
{/if}
