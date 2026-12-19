<script lang="ts">
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Label } from '$lib/components/ui/label'
  import { Textarea } from '$lib/components/ui/textarea'
  import { DeviceJoinMounts } from '$lib/components/add-device/device-join-mounts'
  import type { EnrollmentCodeIssueResult } from '$lib/vault/enrollment-issue-failure'
  import {
    KeyringEnrollmentIssue,
    enrollmentPassphraseReady,
    type EnrollmentCodeIssueRequest,
  } from '$lib/vault/password-enrollment-issue'
  import {
    InviteChoiceShapeKind,
    InviteProviderChoiceKind,
    InviteProviderChoices,
    type InviteKeyOption,
    type InviteProviderChoice,
  } from '$lib/vault/invite-provider-choice'
  import type { EnrollmentCredentialChoice } from '$app-wasm'

  import { tick, untrack, type Snippet } from 'svelte'
  import type { KeyboardEventHandler } from 'svelte/elements'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import {
    Ban,
    Check,
    ChevronDown,
    Cloud,
    Copy,
    KeyRound,
    Plus,
    QrCode,
    RefreshCw,
  } from '@lucide/svelte'
  import { DriveInviteMode, InviteRowState } from './onboard-device/invite-row-state'
  import DriveInviteOptions from './onboard-device/DriveInviteOptions.svelte'
  import InviteRow from './onboard-device/InviteRow.svelte'
  import IssuedInvite from '$lib/components/onboard-device/IssuedInvite.svelte'
  import SentinelOnboardingGuidance from '$lib/components/onboard-device/SentinelOnboardingGuidance.svelte'
  import { Button } from '$lib/components/ui/button'
  import AuthorizedAccountsPanel from '$lib/components/AuthorizedAccountsPanel.svelte'
  import {
    localizeProviderLabel,
    localizedProviderStorageDetail,
    type StorageProvider,
  } from '$lib/auth/providers'
  import {
    SharedProviderAccountsKind,
    SharedProviderAccountsOf,
  } from '$lib/components/shared-provider-accounts'
  import {
    SharedJoinerSelectionKind,
    SharedJoinerSelections,
    type SharedJoinerSelection,
  } from '$lib/vault/shared-joiner-selection'
  import type { VaultState } from '$lib/vault.svelte'
  import { VaultType } from '$lib/vault/architecture-model'

  type PhraseKeyEvent = Parameters<KeyboardEventHandler<HTMLTextAreaElement>>[0]

  let {
    vault,
    mounts,
    singleMount = false,
    isBusy,
    onIssueCode,
    onClearCode,
    manualJoin,
    joinSteps = false,
    done,
    setupLabel,
    onAddS3Key,
  }: {
    vault: VaultState
    /** Remote provider rows that carry this keyring's control log. */
    mounts: StorageProvider[]
    singleMount?: boolean
    isBusy: boolean
    onIssueCode: (
      args: EnrollmentCodeIssueRequest,
    ) => Promise<EnrollmentCodeIssueResult>
    onClearCode: () => void
    /** How to join without a camera, shown under the invite. */
    manualJoin: string
    joinSteps?: boolean
    /** Leaves the flow once the invite is out. */
    setupLabel?: string
    done: Snippet
    /** Opens the Sync page, where a provider's accounts are authorized. */
    /** Opens the Sync page with this S3 provider's Add key form. */
    onAddS3Key: (providerId: string) => void
  } = $props()

  /** Providers left out of the invite; every other one is in it. */
  let excludedIds = $state<string[]>([])
  /** The key each GitHub or S3 provider gives the new device. */
  let credentials = $state<Record<string, EnrollmentCredentialChoice>>({})
  /** The authorized account each Google Drive or iCloud invite names. */
  let joiners = $state<Record<string, SharedJoinerSelection>>({})
  let settingsOpen = $state(false)
  const settingsTrigger = new FormControlFocus<HTMLButtonElement>()
  let editingPhrase = $state(false)
  let generationFailed = $state(false)
  function suggestPassphrase(previous = ''): string {
    try {
      const phrase = vault.keyringControl.newPassphrase()
      generationFailed = false
      return phrase
    } catch {
      editingPhrase = true
      generationFailed = true
      return previous
    }
  }

  const phraseEditor = new FormControlFocus<HTMLTextAreaElement>()
  let draftCopied = $state(false)
  let draftRevision = 0

  function resetCopy(): void {
    draftRevision++
    draftCopied = false
  }

  async function copyDraft(): Promise<void> {
    const editor = phraseEditor.ref
    if (!editor || editor.disabled || !editor.value) return
    const revision = ++draftRevision
    const value = editor.value
    const current = () =>
      editor.isConnected &&
      !editor.disabled &&
      editor.value === value &&
      revision === draftRevision
    try {
      await navigator.clipboard.writeText(value)
      if (current()) draftCopied = true
    } catch {
      if (!current()) return
      draftCopied = false
      editor.focus()
      editor.select()
    }
  }

  let localError = $state('')
  let isGenerating = $state(false)
  let requestedHere = $state(false)
  const issued = $derived(vault.issuedEnrollment)
  const formId = $props.id()
  let heading = $state<HTMLHeadingElement>()

  const compatibleMounts = $derived.by(() => {
    const mountRequest: ConstructorParameters<typeof DeviceJoinMounts>[0] = {
      mounts,
      replication: vault.vaultArchitecture.replication_type,
    }
    return new DeviceJoinMounts(mountRequest).compatible
  })
  const driveMounts = $derived(
    compatibleMounts.flatMap((mount) => {
      const provider = mount.provider
      if (provider.type !== 'oauth-file' || provider.preset !== 'google-drive')
        return []
      return [{ ...mount, provider }]
    }),
  )
  let mode = $state<DriveInviteMode>(DriveInviteMode.Private)
  let passphrase = $state(untrack(() => driveMounts.length ? '' : suggestPassphrase()))

  function chooseLink(choice: DriveInviteMode) {
    mode = choice
    passphrase = suggestPassphrase()
    localError = ''
  }

  async function issueDrive(providerId: string) {
    if (isGenerating || isBusy) return
    onClearCode()
    localError = ''
    isGenerating = true
    requestedHere = true
    try {
      const result = await new KeyringEnrollmentIssue(vault).issueDriveInvite(providerId)
      if (result.isErr()) localError = vault.t(result.error.translationKey)
    } finally {
      isGenerating = false
    }
  }

  const availableMounts = $derived(mode === DriveInviteMode.Share ? driveMounts : compatibleMounts)
  const invitedMounts = $derived(
    availableMounts.filter((provider) => !excludedIds.includes(provider.id)),
  )
  const isSentinelVault = $derived(
    vault.vaultArchitecture.vault_type === VaultType.Sentinel,
  )
  function providerLabel(provider: StorageProvider): string {
    const labelRequest: Parameters<typeof localizeProviderLabel>[0] = {
      label: provider.label,
      t: vault.t,
    }
    return localizeProviderLabel(labelRequest)
  }

  function toggleProvider(providerId: string): void {
    excludedIds = excludedIds.includes(providerId)
      ? excludedIds.filter((id) => id !== providerId)
      : [...excludedIds, providerId]
  }

  function credentialOf(providerId: string): EnrollmentCredentialChoice {
    const chosen = credentials[providerId]
    return chosen ? chosen : InviteProviderChoices.INVITER
  }

  function joinerOf(providerId: string): SharedJoinerSelection {
    const picked = joiners[providerId]
    return picked ? picked : SharedJoinerSelections.NONE
  }

  type KeyPick = {
    readonly providerId: string
    readonly option: InviteKeyOption
  }

  function pickKey({ providerId, option }: KeyPick): void {
    credentials[providerId] = option.choice
  }

  /** What a chip leaving the key out means, on hover and to readers. */
  function optionHint(option: InviteKeyOption): string {
    switch (option.choice.kind) {
      case 'joinerProvides':
        return vault.t(I18N_KEYS.OnboardDeviceInviteJoinerHint)
      case 'inviter':
      case 'savedKey':
        return ''
    }
  }

  /** What the invite carries for one ticked provider. */
  function choiceOf(provider: StorageProvider): InviteProviderChoice {
    const shape = InviteProviderChoices.shapeOf(provider)
    switch (shape.kind) {
      case InviteChoiceShapeKind.SharedAccount:
        return {
          kind: InviteProviderChoiceKind.Shared,
          providerId: provider.id,
          joiner: joinerOf(provider.id),
        }
      case InviteChoiceShapeKind.S3Key:
      case InviteChoiceShapeKind.GithubToken:
      case InviteChoiceShapeKind.Fixed:
        return {
          kind: InviteProviderChoiceKind.Personal,
          providerId: provider.id,
          credential: credentialOf(provider.id),
        }
    }
  }

  /** Whether a ticked shared provider has no account picked yet. */
  function awaitsAccount(choice: InviteProviderChoice): boolean {
    switch (choice.kind) {
      case InviteProviderChoiceKind.Personal:
        return false
      case InviteProviderChoiceKind.Shared:
        return choice.joiner.kind === SharedJoinerSelectionKind.None
    }
  }

  const inviteTitle = $derived.by(() => {
    if (!setupLabel) return vault.t(I18N_KEYS.AddDeviceInviteTitle)
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.AddDeviceInviteNamedTitle,
      replacements: { name: setupLabel },
    }
    return vault.t(request)
  })

  const missingRequirement = $derived.by(() => {
    if (generationFailed && !passphrase.trim())
      return I18N_KEYS.AddDevicePassphraseGenerationFailed
    // The receiver accepts a single line; visual wrapping never changes it.
    if (/[\r\n]/.test(passphrase)) return I18N_KEYS.AddDevicePassphraseOneLine
    if (invitedMounts.length === 0)
      return I18N_KEYS.ErrorsCloudSyncProviderRequired
    if (invitedMounts.some((provider) => awaitsAccount(choiceOf(provider)))) {
      return I18N_KEYS.OnboardDeviceSharedIdentityRequired
    }
    if (!enrollmentPassphraseReady(passphrase)) {
      return I18N_KEYS.IdentityControlErrorPassphraseShort
    }
    return ''
  })

  const sharedMounts = $derived(
    invitedMounts.filter(
      (mount) =>
        InviteProviderChoices.shapeOf(mount).kind ===
        InviteChoiceShapeKind.SharedAccount,
    ),
  )
  const linkStep = $derived(sharedMounts.length ? 2 : 1)
  const waitingForRecipient = $derived(
    sharedMounts.some((mount) => awaitsAccount(choiceOf(mount))),
  )

  const settingsSummary = $derived.by(() => {
    if (!singleMount) return invitedMounts.map(providerLabel).join(', ')
    const [provider] = invitedMounts
    if (!provider) return ''
    const shape = InviteProviderChoices.shapeOf(provider)
    let options: readonly InviteKeyOption[] = []
    if (shape.kind === InviteChoiceShapeKind.S3Key)
      options = InviteProviderChoices.s3Options(shape.connection)
    else if (shape.kind === InviteChoiceShapeKind.GithubToken)
      options = InviteProviderChoices.githubOptions()
    const choice = options.find(
      (option) =>
        option.value ===
        InviteProviderChoices.valueOf(credentialOf(provider.id)),
    )
    return choice
      ? [choice.id, vault.t(choice.labelKey)].filter(Boolean).join(' · ')
      : ''
  })

  $effect(() => {
    if (settingsOpen || waitingForRecipient) resetCopy()
  })

  function dismissSettings(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !settingsOpen) return
    event.stopPropagation()
    event.preventDefault()
    settingsOpen = false
    settingsTrigger.focus()
  }

  async function newInvite(): Promise<void> {
    onClearCode()
    requestedHere = false
    resetCopy()
    editingPhrase = false
    generationFailed = false
    if (driveMounts.length) excludedIds = []
    mode = DriveInviteMode.Private
    passphrase = driveMounts.length ? '' : suggestPassphrase()
    joiners = {}
    settingsOpen = false
    localError = ''
    await tick()
    const focus: FocusOptions = { preventScroll: true }
    heading?.focus(focus)
  }

  const missingNotice = $derived(
    generationFailed
      ? I18N_KEYS.AddDevicePassphraseGenerationFailed
      : missingRequirement !== I18N_KEYS.OnboardDeviceSharedIdentityRequired &&
          missingRequirement,
  )
  function providerDetail(provider: StorageProvider): string {
    const detailRequest: Parameters<typeof localizedProviderStorageDetail>[0] =
      { provider, t: vault.t }
    return localizedProviderStorageDetail(detailRequest)
  }

  async function submitOnboard() {
    if (
      isBusy ||
      isGenerating ||
      settingsOpen ||
      waitingForRecipient ||
      missingRequirement
    )
      return
    localError = ''
    onClearCode()
    if (invitedMounts.length === 0) {
      localError = vault.t(I18N_KEYS.ErrorsCloudSyncProviderRequired)
      return
    }
    const choices = invitedMounts.map((provider) => choiceOf(provider))
    if (choices.some((choice) => awaitsAccount(choice))) {
      localError = vault.t(I18N_KEYS.OnboardDeviceSharedIdentityRequired)
      return
    }
    resetCopy()
    requestedHere = true
    isGenerating = true
    try {
      const issueRequest: EnrollmentCodeIssueRequest = {
        providers: choices,
        passphrase,
      }
      const issued = await onIssueCode(issueRequest)
      if (issued.isErr()) {
        requestedHere = false
        localError = vault.t(issued.error.translationKey)
      }
    } finally {
      isGenerating = false
    }
  }
</script>

{#snippet keyChips(
  provider: StorageProvider,
  options: readonly InviteKeyOption[],
)}
  {@const shape = InviteProviderChoices.shapeOf(provider)}
  {@const chosen = InviteProviderChoices.valueOf(credentialOf(provider.id))}
  <div
    class="flex flex-wrap items-center gap-1.5 pl-7"
    class:guided-keys={Boolean(setupLabel)}
    role="radiogroup"
    aria-label={vault.t(I18N_KEYS.OnboardDeviceInviteKey)}
    data-testid="onboard-key-{provider.id}"
  >
    {#if setupLabel}<p class="w-full font-medium">
        {vault.t(I18N_KEYS.OnboardDeviceInviteKey)}
      </p>{/if}
    {#each options as option (option.value)}
      {@const picked = option.value === chosen}
      {@const pick: KeyPick = { providerId: provider.id, option }}
      {#snippet optionLabel()}
        {#if option.id}
          <KeyRound class="size-3.5 shrink-0" aria-hidden="true" />
          <span class="min-w-0 truncate font-mono">{option.id}</span>
          <span class="nk-tag shrink-0 text-muted-foreground"
            >{vault.t(option.labelKey)}</span
          >
        {:else}
          {#if optionHint(option)}
            <Ban class="size-3.5 shrink-0" aria-hidden="true" />
          {:else}
            <KeyRound class="size-3.5 shrink-0" aria-hidden="true" />
          {/if}
          <span>{vault.t(option.labelKey)}</span>
        {/if}
      {/snippet}
      {#if setupLabel}
        <Label variant="plain" class="key-option">
          <input
            type="radio"
            name="{formId}-key-{provider.id}"
            checked={picked}
            disabled={isBusy || isGenerating}
            data-testid="onboard-key-option-{option.value}"
            onchange={() => pickKey(pick)}
            onkeydown={dismissSettings}
          />
          {@render optionLabel()}
        </Label>
      {:else}
        <Button
          variant="plain"
          role="radio"
          aria-checked={picked}
          title={optionHint(option)}
          class="inline-flex h-8 max-w-full items-center gap-1.5 border px-2.5 text-xs transition-colors disabled:opacity-50 {picked
            ? 'border-foreground/70 bg-background text-foreground'
            : 'border-border text-muted-foreground hover:border-foreground/40 hover:text-foreground'}"
          data-testid="onboard-key-option-{option.value}"
          disabled={isBusy || isGenerating}
          onclick={() => pickKey(pick)}
          onkeydown={dismissSettings}
        >
          {@render optionLabel()}
        </Button>
      {/if}
    {/each}
    {#if shape.kind === InviteChoiceShapeKind.S3Key}
      <Button
        variant="plain"
        class={setupLabel
          ? 'inline-flex min-h-11 items-center gap-2 rounded-[var(--button-radius-compact)] bg-card px-3 text-sm font-medium hover:bg-accent disabled:opacity-50'
          : 'inline-flex h-8 items-center gap-1.5 border border-dashed border-border px-2.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground disabled:opacity-50'}
        data-testid="onboard-add-key-{provider.id}"
        disabled={isBusy || isGenerating}
        onclick={() => onAddS3Key(provider.id)}
        onkeydown={dismissSettings}
      >
        <Plus class="size-3.5" aria-hidden="true" />
        {vault.t(I18N_KEYS.OnboardDeviceInviteAddKey)}
      </Button>
    {/if}
  </div>
{/snippet}

<section
  class="grid grid-cols-[minmax(0,1fr)] gap-6 animate-in fade-in duration-200"
  class:guided-editor={Boolean(setupLabel)}
  data-testid="onboard-device-panel"
>
  {#if !joinSteps}
    <header class="grid gap-1.5" class:setup-dock-context={Boolean(setupLabel)}>
      <h2
        bind:this={heading}
        tabindex="-1"
        data-testid="onboard-settings-heading"
        class="text-xl font-semibold tracking-tight text-foreground"
      >
        {inviteTitle}
      </h2>
    </header>
  {/if}
  {#each issued ? [issued] : [] as receipt (receipt)}
    <IssuedInvite
      {vault}
      issued={receipt}
      scrollOnIssue={requestedHere}
      {manualJoin}
      {joinSteps}
      {done}
      inline={Boolean(setupLabel)}
      onNewInvite={newInvite}
    />
  {:else}
    {#if driveMounts.length && mode === DriveInviteMode.Private}
      <DriveInviteOptions
        {vault}
        {driveMounts}
        {chooseLink}
        {issueDrive}
        {localError}
        disabled={isBusy || isGenerating}
        {isGenerating}
      />
    {:else}
    {#if driveMounts.length}
      <Button variant="setup-secondary" disabled={isBusy || isGenerating} onclick={newInvite}>
        {vault.t(I18N_KEYS.CommonCancel)}
      </Button>
    {/if}
    <form
      class="grid grid-cols-[minmax(0,1fr)]"
      onsubmit={(event) => {
        event.preventDefault()
        void submitOnboard()
      }}
    >
      {#if !singleMount || !sharedMounts.length}
        <section
          class="invite-settings"
          data-testid="invite-row-settings"
          aria-current={settingsOpen ? 'step' : 'false'}
          aria-labelledby="{formId}-settings-title"
        >
          <Button
            variant="plain"
            id="{formId}-settings-title"
            class="settings-trigger"
            {@attach settingsTrigger.attach}
            aria-expanded={settingsOpen}
            aria-controls="{formId}-settings"
            data-testid="invite-provider-settings"
            disabled={isBusy || isGenerating}
            onclick={() => (settingsOpen = !settingsOpen)}
            onkeydown={dismissSettings}
          >
            <span
              >{vault.t(
                singleMount
                  ? I18N_KEYS.OnboardDeviceInviteKey
                  : I18N_KEYS.OnboardDeviceInviteProviders,
              )}</span
            >
            {#if settingsSummary}<span class="settings-summary"
                >{settingsSummary}</span
              >{/if}
            <ChevronDown size={15} aria-hidden="true" />
          </Button>
          <div id="{formId}-settings" hidden={!settingsOpen}>
            <ul
              class="grid grid-cols-[minmax(0,1fr)] gap-1.5"
              data-testid="onboard-provider-list"
            >
              {#each availableMounts as provider (provider.id)}
                {@const ticked = !excludedIds.includes(provider.id)}
                {@const shape = InviteProviderChoices.shapeOf(provider)}
                <li
                  class:guided-mount={Boolean(setupLabel)}
                  class="grid grid-cols-[minmax(0,1fr)] gap-2 border px-3 py-2.5 text-sm transition-colors {ticked
                    ? 'border-foreground/50 bg-accent text-foreground'
                    : 'border-border text-muted-foreground'}"
                >
                  {#if !setupLabel || !singleMount}
                    <div class="flex w-full items-center gap-3">
                      {#if !singleMount}
                        <Checkbox
                          aria-label={providerLabel(provider)}
                          class="size-4 shrink-0 accent-foreground"
                          checked={ticked}
                          data-testid="onboard-provider-{provider.id}"
                          disabled={isBusy || isGenerating}
                          onchange={() => toggleProvider(provider.id)}
                          onkeydown={dismissSettings}
                        />
                      {/if}
                      <Cloud class="size-4 shrink-0 opacity-80" />
                      <span class="min-w-0 flex-1">
                        <span class="block truncate font-medium"
                          >{providerLabel(provider)}</span
                        >
                        {#if !setupLabel}
                          <span
                            class="block truncate text-xs text-muted-foreground"
                            data-testid="onboard-provider-detail-{provider.id}"
                          >
                            {providerDetail(provider)}
                          </span>
                        {/if}
                      </span>
                    </div>
                  {/if}
                  {#if ticked}
                    {#if shape.kind === InviteChoiceShapeKind.S3Key}
                      {@const options = InviteProviderChoices.s3Options(
                        shape.connection,
                      )}
                      {@render keyChips(provider, options)}
                    {:else if shape.kind === InviteChoiceShapeKind.GithubToken}
                      {@render keyChips(
                        provider,
                        InviteProviderChoices.githubOptions(),
                      )}
                    {/if}
                  {/if}
                </li>
              {/each}
            </ul>
          </div>
        </section>
      {/if}
      <ol aria-label={inviteTitle}>
        {#if sharedMounts.length}
          <InviteRow
            step={1}
            label={vault.t(I18N_KEYS.AddDeviceRecipient)}
            testId="invite-row-recipient"
            state={!waitingForRecipient
              ? { complete: vault.t(I18N_KEYS.FirstRunGuideComplete) }
              : settingsOpen
                ? InviteRowState.Pending
                : InviteRowState.Active}
          >
            <div class="recipient-fields" hidden={settingsOpen}>
              {#each sharedMounts as provider (provider.id)}
                {@const accounts = SharedProviderAccountsOf.row(provider)}
                {#if accounts.kind === SharedProviderAccountsKind.Listed}
                  {#if sharedMounts.length > 1}<p class="text-sm">
                      {providerLabel(provider)}
                    </p>{/if}
                  <AuthorizedAccountsPanel
                    {vault}
                    payload={accounts.payload}
                    shareTitle={providerLabel(provider)}
                    guided
                    selectable
                    shareDrive={mode === DriveInviteMode.Share}
                    bind:selection={
                      () => joinerOf(provider.id),
                      (picked: SharedJoinerSelection) => {
                        joiners[provider.id] = picked
                        localError = ''
                      }
                    }
                    disabled={isBusy || isGenerating}
                  />
                {/if}
              {/each}
            </div>
          </InviteRow>
        {/if}

        {#if waitingForRecipient || settingsOpen}
          <InviteRow
            label={vault.t(I18N_KEYS.AddDeviceSharingPreview)}
            step={linkStep}
            testId="invite-row-link"
          />
        {:else}
          <InviteRow
            label={vault.t(I18N_KEYS.AddDeviceSharingPreview)}
            step={linkStep}
            testId="invite-row-link"
            state={InviteRowState.Active}
          >
            {#if localError}
              <p
                role="alert"
                class="text-xs text-destructive"
                data-testid="onboard-error"
              >
                {localError}
              </p>
            {/if}

            <div
              class={setupLabel
                ? 'grid justify-items-start gap-2'
                : 'flex flex-wrap items-center gap-x-6 gap-y-3'}
              class:guided-submit={Boolean(setupLabel)}
            >
              {#if missingNotice}
                <p
                  class="text-sm text-muted-foreground"
                  id="{formId}-missing"
                  role="status"
                >
                  {vault.t(missingNotice)}
                </p>
              {/if}
              <Button
                type="submit"
                variant={setupLabel ? 'ghost' : 'default'}
                class={setupLabel
                  ? 'device-setup-primary'
                  : 'device-setup-primary nk-go h-11 px-5'}
                disabled={isBusy || isGenerating || Boolean(missingRequirement)}
                {...missingNotice
                  ? { 'aria-describedby': formId + '-missing' }
                  : {}}
                data-testid="onboard-device-submit"
              >
                {#if isGenerating}
                  <RefreshCw
                    class="size-4 motion-safe:animate-spin"
                    aria-hidden="true"
                  />
                  <span data-testid="onboard-generating" role="status"
                    >{vault.t(I18N_KEYS.OnboardDeviceGenerating)}</span
                  >
                {:else}
                  <QrCode class="size-4" />
                  {vault.t(I18N_KEYS.AddDeviceGenerateInvite)}
                {/if}
              </Button>
            </div>
            <div class="customize">
              <Button
                variant="setup-secondary"
                data-testid="onboard-customize-passphrase"
                aria-expanded={editingPhrase}
                aria-controls="{formId}-customize"
                disabled={isBusy || isGenerating}
                onclick={() => {
                  resetCopy()
                  editingPhrase = !editingPhrase
                }}
              >
                {vault.t(I18N_KEYS.AddDeviceCustomizePassphrase)}
                <ChevronDown size={15} aria-hidden="true" />
              </Button>
              <div id="{formId}-customize" hidden={!editingPhrase}>
                {#if editingPhrase}
                  <Label variant="plain" for="onboard-passphrase" class="sr-only"
                    >{vault.t(I18N_KEYS.AddDevicePassphraseLabel)}</Label
                  >
                  <div
                    class="flex items-stretch border border-border bg-background focus-within:ring-2 focus-within:ring-ring"
                    class:phrase-field={Boolean(setupLabel)}
                  >
                    <div class="min-w-0 flex-1">
                      <Textarea
                        variant="plain"
                        id="onboard-passphrase"
                        rows={3}
                        wrap="soft"
                        autocapitalize="none"
                        onkeydown={(event: PhraseKeyEvent) => {
                          if (event.key === 'Enter' && !event.isComposing) {
                            event.preventDefault()
                            event.currentTarget.form?.requestSubmit()
                          }
                        }}
                        class="nk-passphrase w-full min-w-0 bg-transparent px-4 py-3 outline-none"
                        oninput={() => {
                          generationFailed = false
                          resetCopy()
                        }}
                        {@attach phraseEditor.attach}
                        bind:value={passphrase}
                        aria-describedby="{formId}-phrase-guidance"
                        autocomplete="off"
                        spellcheck="false"
                        disabled={isBusy || isGenerating}
                        data-testid="onboard-passphrase-input"
                      />
                    </div>
                    <Button
                      variant="plain"
                      class="grid w-12 shrink-0 place-items-center border-l border-border text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:opacity-50"
                      disabled={isBusy || isGenerating}
                      data-testid="onboard-new-passphrase-btn"
                      aria-label={vault.t(I18N_KEYS.AddDeviceRegenerate)}
                      title={vault.t(I18N_KEYS.AddDeviceRegenerate)}
                      onclick={() => {
                        resetCopy()
                        passphrase = suggestPassphrase(passphrase)
                      }}
                    >
                      <RefreshCw class="size-4" aria-hidden="true" />
                    </Button>
                  </div>

                  <div class="phrase-help">
                    <p
                      id="{formId}-phrase-guidance"
                      data-testid="onboard-passphrase-guidance"
                    >
                      {vault.t(I18N_KEYS.IdentityControlOnboardPassphraseHint)}
                    </p>
                    <Button
                      variant="setup-secondary"
                      class="inline-flex min-h-11 items-center gap-2"
                      data-testid="onboard-copy-draft-passphrase"
                      disabled={isBusy || isGenerating || !passphrase}
                      aria-label={vault.t(
                        draftCopied
                          ? I18N_KEYS.AddDeviceCopied
                          : I18N_KEYS.AddDeviceCopyPassphrase,
                      )}
                      onclick={copyDraft}
                    >
                      {#if draftCopied}<Check
                          size={15}
                          aria-hidden="true"
                        />{:else}<Copy size={15} aria-hidden="true" />{/if}
                      {vault.t(
                        draftCopied
                          ? I18N_KEYS.AddDeviceCopied
                          : I18N_KEYS.AddDeviceCopy,
                      )}
                    </Button>
                  </div>
                {/if}
              </div>
            </div>
          </InviteRow>
        {/if}
        <InviteRow
          step={linkStep + 1}
          testId="invite-row-passphrase"
          label={vault.t(I18N_KEYS.AddDevicePassphraseLabel)}
        />
      </ol>
    </form>
    {/if}
  {/each}

  {#if isSentinelVault}
    <SentinelOnboardingGuidance
      {vault}
      readyParticipants={((v) => (v ? v : 0))(
        vault.vaultArchitecture.sentinel_ready_participants,
      )}
      requiredParticipants={((v) => (v ? v : 0))(
        vault.vaultArchitecture.sentinel_required_participants,
      )}
      compatibleProviderCount={compatibleMounts.length}
    />
  {/if}
</section>

<style>
  .invite-settings {
    min-width: 0;
    margin-block-end: 0.75rem;
  }
  .invite-settings :global(.settings-trigger) {
    display: flex;
    gap: 0.5rem;
    width: 100%;
    min-height: 44px;
    align-items: center;
    text-align: start;
    font-size: 0.875rem;
    overflow-wrap: anywhere;
  }
  .invite-settings :global(.settings-trigger:focus-visible) {
    outline: 2px solid var(--setup-signal, var(--ring));
    outline-offset: 2px;
  }
  .invite-settings :global(.settings-trigger svg) {
    margin-inline-start: auto;
    flex-shrink: 0;
  }
  .invite-settings :global(.settings-trigger[aria-expanded='true'] svg) {
    transform: rotate(180deg);
  }
  .settings-summary {
    color: var(--setup-quiet, var(--muted-foreground));
  }
  .recipient-fields {
    display: grid;
    gap: 0.5rem;
    min-width: 0;
  }
  [hidden] {
    display: none;
  }

  .guided-editor {
    gap: 1rem;
  }
  .guided-editor form {
    row-gap: 0.75rem;
  }
  .customize > :global(button) {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.75rem;
    color: var(--setup-quiet, var(--muted-foreground));
    font-size: 0.8125rem;
  }
  .customize > :global(button[aria-expanded='true'] svg) {
    transform: rotate(180deg);
  }
  .phrase-help {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.125rem 0.75rem;
    color: var(--setup-quiet, var(--muted-foreground));
    font-size: 0.8125rem;
  }
  .phrase-help p {
    flex: 1 1 14rem;
  }
  .phrase-help :global(button) {
    flex: none;
  }
  .phrase-field {
    align-items: stretch;
    border-color: var(--setup-dim);
    background: var(--setup-canvas);
  }
  .phrase-field > div {
    align-self: center;
    padding-block: 0.5rem;
  }
  .customize :global(textarea) {
    display: block;
    field-sizing: content;
    resize: vertical;
    overflow-wrap: anywhere;
  }
  .phrase-field :global(textarea) {
    padding: 0 0.875rem;
    line-height: 1.5;
  }
  .phrase-field :global(button) {
    min-height: 44px;
    border-color: var(--setup-rule);
  }
  .guided-editor form {
    width: 100%;
    min-width: 0;
  }
  .guided-editor :global(.nk-passphrase) {
    font-size: 1rem;
    letter-spacing: 0.015em;
  }
  .guided-submit :global(button) {
    min-height: 3rem;
    width: 100%;
  }

  .guided-keys {
    padding: 0;
    gap: 0.45rem 1rem;
  }
  .guided-keys :global(.key-option) {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    min-width: 0;
    min-height: 44px;
    cursor: pointer;
  }
  :global(.key-option) input {
    accent-color: var(--setup-ink);
  }
  .guided-mount {
    border: 0;
    padding: 0;
    background: transparent;
  }
</style>
