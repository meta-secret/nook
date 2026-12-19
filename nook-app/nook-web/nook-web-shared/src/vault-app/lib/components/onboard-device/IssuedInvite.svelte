<script lang="ts">
  import { Input, InputOwnership } from '$lib/components/ui/input'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { Label } from '$lib/components/ui/label'
  import { onMount, tick, type Snippet } from 'svelte'
  import type { MouseEventHandler } from 'svelte/elements'
  import { CopiedInviteField, InviteRowState } from './invite-row-state'
  import { copySelectedPhrase } from './copy-selected-phrase'
  import DriveJoinSteps from './DriveJoinSteps.svelte'
  import DriveInviteIdentity from './DriveInviteIdentity.svelte'
  import InviteRow from './InviteRow.svelte'
  import {
    ArrowRight,
    Check,
    Copy,
    Monitor,
    QrCode,
    RefreshCw,
    Smartphone,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { enrollmentBrowser } from '$lib/enrollment/code'
  import { EnrollmentQrPresentation } from '$lib/enrollment/qr'
  import type { VaultState } from '$lib/vault.svelte'
  import type {
    IssuedEnrollment,
    IssuedEnrollmentAccount,
  } from '$lib/vault/state/session.svelte'

  type InviteLinkClick = Parameters<MouseEventHandler<HTMLInputElement>>[0]

  let {
    vault,
    issued,
    inline = false,
    scrollOnIssue = false,
    manualJoin,
    joinSteps = false,
    done,
    onNewInvite,
  }: {
    vault: VaultState
    issued: IssuedEnrollment
    inline?: boolean
    scrollOnIssue?: boolean
    manualJoin: string
    joinSteps?: boolean
    done: Snippet
    onNewInvite: () => void
  } = $props()

  let showOtherWays = $state(false)
  const showHandoff = $derived(!issued.driveAccount || (showOtherWays && !joinSteps))
  const linkStep = $derived(issued.accounts.length ? 2 : 1)
  const enrollmentLink = $derived.by(() => {
    if (!showHandoff) return ''
    const request: Parameters<typeof enrollmentBrowser.buildEnrollmentLink>[0] =
      {
        code: issued.code,
        baseUrl: enrollmentBrowser.getEnrollmentLinkBase(),
      }
    return enrollmentBrowser.buildEnrollmentLink(request)
  })
  const symbol = $derived(
    showHandoff && EnrollmentQrPresentation.fits(enrollmentLink)
      ? EnrollmentQrPresentation.inviteSymbol(enrollmentLink)
      : false,
  )
  let revealLink = $state(false)
  let copied = $state(CopiedInviteField.None)
  let copyRevision = 0
  const field = new FormControlFocus<HTMLInputElement>()
  let phrase = $state<HTMLElement>()

  let handoff = $state<HTMLDivElement>()

  onMount(() => {
    if (!scrollOnIssue || issued.driveAccount) return
    const frame = requestAnimationFrame(() => {
      if (!handoff?.isConnected) return
      const target = handoff.querySelector<HTMLElement>('.qr, .link-actions')
      if (!target) return
      const step = handoff.closest('li')
      if (!step) return
      const bounds = target.getBoundingClientRect()
      if (!bounds.height) return
      const top = step.getBoundingClientRect().top
      const gutter = 12
      const height = window.innerHeight
      const available = height - 2 * gutter
      const fitsTogether = bounds.bottom - top <= available
      const showHeading =
        bounds.height > available || (fitsTogether && top < gutter)
      if (
        !showHeading &&
        bounds.top >= gutter &&
        bounds.bottom <= height - gutter
      )
        return
      const options: ScrollIntoViewOptions = {
        block: showHeading ? 'start' : 'nearest',
        behavior: 'instant',
      }
      if (showHeading) step.scrollIntoView(options)
      else target.scrollIntoView(options)
    })
    return () => cancelAnimationFrame(frame)
  })

  function accountInstruction(account: IssuedEnrollmentAccount): string {
    const service = vault.t(
      account.service === 'icloud'
        ? I18N_KEYS.ProviderPickerIcloud
        : I18N_KEYS.ProviderPickerGoogleDrive,
    )
    const request: Parameters<typeof vault.t>[0] = {
      key: I18N_KEYS.AddDeviceHandoffNamedAccount,
      replacements: { service, account: account.email },
    }
    return vault.t(request)
  }

  async function copyLink() {
    const revision = ++copyRevision
    copied = CopiedInviteField.None
    const current = () => field.ref?.isConnected && revision === copyRevision
    try {
      await navigator.clipboard.writeText(enrollmentLink)
      if (current()) copied = CopiedInviteField.Link
    } catch {
      if (!current()) return
      revealLink = true
      await tick()
      if (!current()) return
      field.focus()
      field.ref?.select()
    }
  }

  async function copyAddress(address: string): Promise<void> {
    const display = phrase
    if (!display?.isConnected) return
    const revision = ++copyRevision
    copied = CopiedInviteField.None
    const current = () => display.isConnected && revision === copyRevision
    try {
      await navigator.clipboard.writeText(address)
      if (current()) copied = CopiedInviteField.Address
    } catch {
      if (current()) copied = CopiedInviteField.AddressFailed
    }
  }

  async function copyPhrase() {
    const display = phrase
    if (!display?.isConnected) return
    const revision = ++copyRevision
    copied = CopiedInviteField.None
    const current = () => display.isConnected && revision === copyRevision
    try {
      await navigator.clipboard.writeText(issued.passphrase)
      if (current()) copied = CopiedInviteField.Phrase
    } catch {
      if (!current()) return
      const range = document.createRange()
      range.selectNodeContents(display)
      const selection = window.getSelection()
      selection?.removeAllRanges()
      selection?.addRange(range)
    }
  }
</script>

{#snippet copyControl()}
  <Button
    variant="plain"
    class="phrase-copy"
    data-testid="onboard-copy-passphrase-btn"
    aria-label={vault.t(
      copied === CopiedInviteField.Phrase
        ? I18N_KEYS.AddDeviceCopied
        : I18N_KEYS.AddDeviceCopyPassphrase,
    )}
    onclick={copyPhrase}
  >
    {#if copied === CopiedInviteField.Phrase}<Check
        size={15}
        aria-hidden="true"
      />{:else}<Copy size={15} aria-hidden="true" />{/if}
    {vault.t(
      copied === CopiedInviteField.Phrase
        ? I18N_KEYS.AddDeviceCopied
        : I18N_KEYS.AddDeviceCopy,
    )}
  </Button>
{/snippet}

{#snippet issuedPhrase()}
  <div class="phrase-field">
    <div class="min-w-0">
      <span
        bind:this={phrase}
        class="nk-passphrase min-w-0 whitespace-pre-wrap"
        data-testid="onboard-passphrase-display">{issued.passphrase}</span
      >
    </div>
    {@render copyControl()}
  </div>
{/snippet}

{#snippet driveWords()}
  <div class="drive-phrase">
    <div class="flex min-w-0 items-center justify-between gap-2">
      <h4 class="min-w-0 text-base font-semibold text-pretty">
        {vault.t(I18N_KEYS.AddDeviceDriveWords)}
      </h4>
      {@render copyControl()}
    </div>
    <ol
      bind:this={phrase}
      class="nk-words drive-words"
      oncopy={copySelectedPhrase(issued.passphrase)}
      aria-label={vault.t(I18N_KEYS.AddDeviceDriveWords)}
      data-testid="onboard-passphrase-display"
    >
      {#each issued.passphrase.split('-') as word, index (index)}
        <li><b>{word}</b></li>
      {/each}
    </ol>
    {#if joinSteps}
      <p class="text-sm leading-relaxed font-normal text-pretty">
        {vault.t(I18N_KEYS.AddDeviceDriveAccept)}
      </p>
    {/if}
  </div>
  {#if issued.cleanupWarning}
    <p role="alert" class="text-sm" data-testid="drive-cleanup-warning">
      {vault.t(I18N_KEYS.AddDeviceDriveCleanupWarning)}
    </p>
  {/if}
{/snippet}

{#if joinSteps && issued.driveAccount}
  <DriveJoinSteps
    {vault}
    account={issued.driveAccount}
    words={driveWords}
    {done}
    {copied}
    {copyAddress}
  />
{:else}
<ol
  aria-label={vault.t(I18N_KEYS.AddDeviceInviteTitle)}
  class="grid min-w-0 grid-cols-[minmax(0,1fr)]"
  data-testid="onboard-enrollment-result"
>
  {#if showHandoff}
    {#if issued.accounts.length}
      <InviteRow
        label={vault.t(I18N_KEYS.AddDeviceRecipient)}
        step={1}
        testId="invite-row-recipient"
        state={{ complete: vault.t(I18N_KEYS.FirstRunGuideComplete) }}
      >
        {#each issued.accounts as account, index (index)}
          <div class="issued-account" data-testid="onboard-issued-account">
            {#if !inline || issued.accounts.length > 1}
              <span>{accountInstruction(account)}</span>
            {:else}
              <strong>{account.email}</strong>
            {/if}
          </div>
        {/each}
      </InviteRow>
    {/if}
    <InviteRow
      step={linkStep}
      numbered={!issued.driveAccount}
      label={vault.t(I18N_KEYS.AddDeviceOpenTitle)}
      testId="invite-row-link"
      state={InviteRowState.Active}
      handoff
      focusOnEntry
    >
      <div class="handoff" bind:this={handoff}>
        <div class="next-device" data-testid="onboard-handoff-method">
          <p>
            {#if symbol}
              {vault.t(I18N_KEYS.AddDeviceOpenScan)}
            {:else}
              <span data-testid="onboard-qr-too-long"
                >{vault.t(I18N_KEYS.AddDeviceQrTooLong)}</span
              >
            {/if}
          </p>
          <span class="device-cue" aria-hidden="true">
            <Monitor size={17} />
            <ArrowRight size={13} />
            <Smartphone size={16} />
          </span>
        </div>
        {#if symbol}
          <div
            class="qr"
            role="img"
            aria-label={vault.t(I18N_KEYS.AddDeviceQrLabel)}
            data-testid="enrollment-qr"
          >
            <svg
              viewBox="0 0 {symbol.size} {symbol.size}"
              shape-rendering="crispEdges"
              aria-hidden="true"
            >
              <rect width="100%" height="100%" fill="white" />
              <path d={symbol.path} fill="black" />
            </svg>
          </div>
        {/if}
        <div class="link-actions">
          <Button
            type="button"
            variant="outline"
            class={issued.driveAccount ? 'min-h-11' : 'device-setup-primary'}
            data-testid="copy-onboard-link-btn"
            onclick={copyLink}
          >
            {#if copied === CopiedInviteField.Link}<Check
                size={16}
                aria-hidden="true"
              />{:else}<Copy size={16} aria-hidden="true" />{/if}
            {vault.t(
              copied === CopiedInviteField.Link
                ? I18N_KEYS.OnboardDeviceCopiedLink
                : I18N_KEYS.OnboardDeviceCopyLink,
            )}
          </Button>
          <Button
            variant="setup-secondary"
            class="min-h-11 text-sm underline underline-offset-4"
            aria-expanded={revealLink}
            aria-controls="issued-manual-link"
            data-testid="onboard-show-link"
            onclick={() => (revealLink = !revealLink)}
          >
            {vault.t(I18N_KEYS.AddDeviceShowLink)}
          </Button>
        </div>
        <div
          class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1"
          id="issued-manual-link"
          hidden={!revealLink}
        >
          <Label variant="plain" for="issued-join-url" class="text-sm"
            >{vault.t(I18N_KEYS.AddDeviceManualCopy)}</Label
          >
          <Input
            variant="setup"
            id="issued-join-url"
            {@attach field.attach}
            type="text"
            readonly
            ownership={InputOwnership.Controlled}
            value={enrollmentLink}
            data-testid="onboarding-link-url"
            class="w-full min-w-0 border border-border bg-background px-3 py-2 font-mono text-xs"
            onclick={(event: InviteLinkClick) => event.currentTarget.select()}
          />
          <p class="text-xs text-muted-foreground">{manualJoin}</p>
        </div>
      </div>
    </InviteRow>
  {/if}
  <InviteRow
    step={linkStep + 1}
    numbered={!issued.driveAccount}
    label={vault.t(
      issued.driveAccount
        ? I18N_KEYS.AddDeviceDriveContinue
        : I18N_KEYS.AddDevicePassphraseLabel,
    )}
    testId="invite-row-passphrase"
    state={showHandoff ? InviteRowState.Ready : InviteRowState.Active}
    focusOnEntry={!showHandoff}
  >
    {#if issued.driveAccount}
      <div
        class="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1"
        data-testid="onboard-passphrase-guidance"
      >
        <DriveInviteIdentity email={issued.driveAccount} />
      </div>
      {@render driveWords()}
    {:else}
      <p class="phrase-instruction" data-testid="onboard-passphrase-guidance">
        {vault.t(I18N_KEYS.IdentityControlOnboardPassphraseHint)}
      </p>
      {@render issuedPhrase()}
    {/if}
    <div
      class:drive-actions={!!issued.driveAccount}
      class:invite-finish={!issued.driveAccount}
    >
      {@render done()}
      {#if issued.driveAccount}
        <Button
          type="button"
          variant="outline"
          class="h-auto min-h-11 whitespace-normal"
          aria-expanded={showOtherWays}
          data-testid="issued-other-ways"
          onclick={() => (showOtherWays = !showOtherWays)}
        >
          <QrCode size={16} aria-hidden="true" />
          {vault.t(I18N_KEYS.AddDeviceDriveQrLink)}
        </Button>
      {/if}
      <Button
        type="button"
        variant={issued.driveAccount ? 'outline' : 'ghost'}
        data-testid="onboard-clear-code-btn"
        class={issued.driveAccount
          ? 'h-auto min-h-11 whitespace-normal'
          : 'new-invite'}
        onclick={onNewInvite}
      >
        <RefreshCw size={16} aria-hidden="true" />{vault.t(
          I18N_KEYS.AddDeviceNewInvite,
        )}
      </Button>
    </div>
  </InviteRow>
</ol>
{/if}

<style>
  .phrase-instruction {
    font-size: 0.875rem;
    color: var(--setup-quiet, var(--muted-foreground));
  }
  .phrase-field {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.375rem 0.75rem;
    padding: 0.375rem 0.375rem 0.375rem 1rem;
    border-left: 2px solid var(--primary);
    background: var(--card);
  }
  .phrase-field :global(.nk-passphrase) {
    font-size: 1rem;
    letter-spacing: 0.01em;
  }
  .drive-phrase {
    container-type: inline-size;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.5rem;
    padding-top: 0.75rem;
    border-top: 1px solid var(--border);
  }
  .drive-words {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    font-size: 0.9375rem;
    counter-reset: word;
  }
  .drive-words li {
    flex: 1 0 auto;
    flex-direction: column;
    gap: 0.25rem;
    max-width: 100%;
    padding: 0.5rem 0.625rem 0.625rem;
    border-bottom: 2px solid var(--primary);
    background: var(--accent);
    color: var(--accent-foreground);
    counter-increment: word;
    overflow-wrap: anywhere;
  }
  .drive-words li::before {
    content: counter(word, decimal-leading-zero) / '';
    color: var(--muted-foreground);
    font-size: 0.6875rem;
    user-select: none;
  }
  .drive-words b {
    font-weight: 600;
  }
  @container (width < 28rem) {
    .drive-words li {
      flex-basis: 100%;
      flex-direction: row;
      align-items: baseline;
      gap: 0.875rem;
      border: none;
      border-inline-start: 2px solid var(--primary);
      padding: 0.375rem 0.75rem;
    }
  }
  .drive-actions {
    display: grid;
    grid-template-columns: repeat(
      auto-fit,
      minmax(min(100%, max(9rem, 40%)), 1fr)
    );
    gap: 0.5rem;
    margin-top: 0.25rem;
  }
  .drive-actions > :global(button:first-child) {
    grid-column: 1 / -1;
    width: 100%;
  }
  :is(.phrase-field, .drive-phrase) :global(.phrase-copy) {
    display: inline-flex;
    flex-shrink: 0;
    align-items: center;
    gap: 0.4rem;
    min-height: 2.75rem;
    padding-inline: 1rem;
    border: 1px solid var(--border);
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    font-weight: 500;
    transition:
      border-color 120ms,
      color 120ms;
  }
  :is(.phrase-field, .drive-phrase) :global(.phrase-copy:hover) {
    border-color: var(--muted-foreground);
    color: var(--foreground);
  }
  :is(.phrase-field, .drive-phrase) :global(.phrase-copy:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .invite-finish {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
    margin-block-start: 0.25rem;
  }
  .invite-finish :global(.new-invite) {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    min-height: 2.75rem;
    padding-inline: 0.75rem;
    color: var(--muted-foreground);
    font-size: 0.8125rem;
    text-decoration: none;
  }
  .invite-finish :global(.new-invite:hover) {
    color: var(--foreground);
    background: transparent;
  }
  .issued-account {
    display: grid;
    gap: 0.125rem;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .issued-account span {
    color: var(--setup-quiet);
    font-size: 0.75rem;
  }
  .issued-account strong {
    font-weight: 550;
  }

  .handoff {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
  }
  .next-device {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    font-size: 0.875rem;
    color: var(--setup-quiet, var(--muted-foreground));
  }
  .device-cue {
    display: none;
  }
  @media (min-width: 48rem) {
    .device-cue {
      display: inline-flex;
      align-items: center;
      gap: 0.25rem;
      color: var(--setup-dim, var(--muted-foreground));
    }
  }
  .qr,
  .qr svg {
    display: block;
    width: 100%;
    aspect-ratio: 1;
    background: white;
    color-scheme: light;
    forced-color-adjust: none;
  }
  .qr,
  .next-device,
  .link-actions {
    scroll-margin-block: 12px;
  }
  .link-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 1rem;
  }
  .link-actions > :global(button) {
    min-height: 2.75rem;
    max-width: 100%;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  [hidden] {
    display: none;
  }
</style>
