<script lang="ts">
  import { onMount, tick, type Snippet } from 'svelte'
  import InviteRow from './InviteRow.svelte'
  import {
    Check,
    ChevronDown,
    Copy,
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

  let {
    vault,
    issued,
    inline = false,
    scrollOnIssue = false,
    manualJoin,
    done,
    onNewInvite,
  }: {
    vault: VaultState
    issued: IssuedEnrollment
    inline?: boolean
    scrollOnIssue?: boolean
    manualJoin: string
    done: Snippet
    onNewInvite: () => void
  } = $props()

  const phraseStep = $derived(issued.accounts.length ? 2 : 1)
  const enrollmentLink = $derived.by(() => {
    const request: Parameters<typeof enrollmentBrowser.buildEnrollmentLink>[0] =
      {
        code: issued.code,
        baseUrl: enrollmentBrowser.getEnrollmentLinkBase(),
      }
    return enrollmentBrowser.buildEnrollmentLink(request)
  })
  const symbol = $derived(
    EnrollmentQrPresentation.fits(enrollmentLink)
      ? EnrollmentQrPresentation.inviteSymbol(enrollmentLink)
      : false,
  )
  let revealLink = $state(false)
  let copied = $state(false)
  const reviewId = $props.id()
  let revealPhrase = $state(false)
  let phraseCopied = $state(false)
  let copyRevision = 0
  let field: HTMLInputElement
  let phrase = $state<HTMLSpanElement>()

  let handoff: HTMLDivElement

  onMount(() => {
    if (!scrollOnIssue) return
    const frame = requestAnimationFrame(() => {
      const target = handoff.querySelector<HTMLElement>('.qr, .link-actions')
      if (!target) return
      const bounds = target.getBoundingClientRect()
      const gutter = 12
      const height = window.innerHeight
      if (
        !bounds.height ||
        (bounds.top >= gutter && bounds.bottom <= height - gutter)
      )
        return
      const anchor =
        bounds.height + 2 * gutter <= height
          ? target
          : handoff.firstElementChild
      const options: ScrollIntoViewOptions = {
        block: 'nearest',
        behavior: 'instant',
      }
      anchor?.scrollIntoView(options)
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
    try {
      await navigator.clipboard.writeText(enrollmentLink)
      copied = true
    } catch {
      copied = false
      revealLink = true
      await tick()
      if (!field?.isConnected) return
      field.focus()
      field.select()
    }
  }

  async function copyPhrase() {
    const display = phrase
    if (!display?.isConnected) return
    const revision = ++copyRevision
    const current = () => display.isConnected && revision === copyRevision
    try {
      await navigator.clipboard.writeText(issued.passphrase)
      if (current()) phraseCopied = true
    } catch {
      if (!current()) return
      phraseCopied = false
      const range = document.createRange()
      range.selectNodeContents(display)
      const selection = window.getSelection()
      selection?.removeAllRanges()
      selection?.addRange(range)
    }
  }
</script>

{#snippet issuedPhrase()}
  <div
    class="flex flex-wrap items-center justify-between gap-x-3 border border-border bg-background px-3 py-2"
  >
    <div class="min-w-0">
      <span
        bind:this={phrase}
        class="nk-passphrase min-w-0 whitespace-pre-wrap"
        data-testid="onboard-passphrase-display">{issued.passphrase}</span
      >
    </div>
    <button
      type="button"
      class="device-setup-secondary inline-flex min-h-9 items-center gap-2 text-xs font-medium"
      data-testid="onboard-copy-passphrase-btn"
      onclick={copyPhrase}
    >
      {#if phraseCopied}<Check size={15} aria-hidden="true" />{:else}<Copy
          size={15}
          aria-hidden="true"
        />{/if}
      {vault.t(
        phraseCopied ? I18N_KEYS.AddDeviceCopied : I18N_KEYS.AddDeviceCopy,
      )}
    </button>
  </div>
{/snippet}

<ol
  aria-label={vault.t(I18N_KEYS.AddDeviceInviteTitle)}
  class="grid min-w-0 grid-cols-[minmax(0,1fr)]"
  data-testid="onboard-enrollment-result"
>
  {#if issued.accounts.length}
    <InviteRow
      label={vault.t(I18N_KEYS.AddDeviceRecipient)}
      step={1}
      testId="invite-row-recipient"
      complete={vault.t(I18N_KEYS.FirstRunGuideComplete)}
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
    label={vault.t(I18N_KEYS.AddDevicePassphraseLabel)}
    step={phraseStep}
    testId="invite-row-passphrase"
    complete={vault.t(I18N_KEYS.FirstRunGuideComplete)}
  >
    <div class="phrase-review">
      <button
        type="button"
        class="device-setup-secondary review-toggle"
        data-testid="onboard-show-passphrase"
        aria-expanded={revealPhrase}
        aria-controls={reviewId}
        onclick={() => {
          revealPhrase = !revealPhrase
          copyRevision++
          phraseCopied = false
        }}
      >
        {vault.t(
          revealPhrase
            ? I18N_KEYS.AddDeviceHidePassphrase
            : I18N_KEYS.AddDeviceShowPassphrase,
        )}
        <ChevronDown size={15} aria-hidden="true" />
      </button>
      <div id={reviewId} hidden={!revealPhrase}>
        {#if revealPhrase}{@render issuedPhrase()}{/if}
      </div>
    </div>
  </InviteRow>
  <InviteRow
    step={phraseStep + 1}
    label={vault.t(I18N_KEYS.AddDeviceSharingPreview)}
    testId="invite-row-link"
    active
    focusOnEntry
  >
    <div class="handoff" bind:this={handoff}>
      <div class="next-device" data-testid="onboard-handoff-method">
        <span class="step-number">04</span>
        <Smartphone size={18} aria-hidden="true" />
        <p>
          <strong>{vault.t(I18N_KEYS.AddDeviceOpenTitle)}</strong>
          {#if symbol}
            <span>{vault.t(I18N_KEYS.AddDeviceOpenScan)}</span>
          {:else}
            <span data-testid="onboard-qr-too-long"
              >{vault.t(I18N_KEYS.AddDeviceQrTooLong)}</span
            >
          {/if}
        </p>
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
          class="device-setup-primary"
          data-testid="copy-onboard-link-btn"
          onclick={copyLink}
        >
          {#if copied}<Check size={16} aria-hidden="true" />{:else}<Copy
              size={16}
              aria-hidden="true"
            />{/if}
          {vault.t(
            copied
              ? I18N_KEYS.OnboardDeviceCopiedLink
              : I18N_KEYS.OnboardDeviceCopyLink,
          )}
        </Button>
        <button
          type="button"
          class="device-setup-secondary min-h-11 text-sm underline underline-offset-4"
          aria-expanded={revealLink}
          aria-controls="issued-manual-link"
          data-testid="onboard-show-link"
          onclick={() => (revealLink = !revealLink)}
        >
          {vault.t(I18N_KEYS.AddDeviceShowLink)}
        </button>
      </div>
      <div
        class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1"
        id="issued-manual-link"
        hidden={!revealLink}
      >
        <label for="issued-join-url" class="text-sm"
          >{vault.t(I18N_KEYS.AddDeviceManualCopy)}</label
        >
        <input
          id="issued-join-url"
          bind:this={field}
          type="text"
          readonly
          value={enrollmentLink}
          data-testid="onboarding-link-url"
          class="device-setup-input w-full min-w-0 border border-border bg-background px-3 py-2 font-mono text-xs"
          onclick={(event) => event.currentTarget.select()}
        />
        <p class="text-xs text-muted-foreground">{manualJoin}</p>
      </div>
    </div>
    <div class="flex flex-wrap items-center gap-3">
      {@render done()}
      <Button
        type="button"
        variant="outline"
        data-testid="onboard-clear-code-btn"
        class="device-setup-secondary"
        onclick={onNewInvite}
      >
        <RefreshCw size={16} aria-hidden="true" />{vault.t(
          I18N_KEYS.AddDeviceNewInvite,
        )}
      </Button>
    </div>
  </InviteRow>
</ol>

<style>
  .phrase-review {
    min-width: 0;
  }
  .review-toggle {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    gap: 0.375rem;
    text-align: start;
    font-size: 0.8125rem;
  }
  .review-toggle :global(svg) {
    flex: none;
  }
  .review-toggle[aria-expanded='true'] :global(svg) {
    transform: rotate(180deg);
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
  }
  .step-number {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: 1.75rem;
    height: 1.75rem;
    border: 1px solid var(--setup-dim, var(--muted-foreground));
    border-radius: 50%;
    font: 400 0.8rem var(--font-mono, monospace);
    font-variant-numeric: tabular-nums;
  }
  .step-number::after {
    content: '';
    position: absolute;
    inset-inline-start: 100%;
    top: 50%;
    width: 0.75rem;
    border-top: 1px solid var(--setup-dim, var(--muted-foreground));
  }
  .next-device :global(svg) {
    flex: none;
    margin-inline: 0.75rem 0.5rem;
  }
  .next-device p {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.125rem 0.45rem;
    min-width: 0;
    font-size: 0.875rem;
  }
  .next-device p span {
    color: var(--setup-quiet, var(--muted-foreground));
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
