<script lang="ts">
  import { onMount, tick, type Snippet } from 'svelte'
  import { Check, Copy, RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import EnrollmentQrCode from '$lib/components/EnrollmentQrCode.svelte'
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
    manualJoin,
    done,
    onNewInvite,
  }: {
    vault: VaultState
    issued: IssuedEnrollment
    inline?: boolean
    manualJoin: string
    done: Snippet
    onNewInvite: () => void
  } = $props()

  const enrollmentLink = $derived.by(() => {
    const request: Parameters<typeof enrollmentBrowser.buildEnrollmentLink>[0] =
      {
        code: issued.code,
        baseUrl: enrollmentBrowser.getEnrollmentLinkBase(),
      }
    return enrollmentBrowser.buildEnrollmentLink(request)
  })
  const fitsQr = $derived(EnrollmentQrPresentation.fits(enrollmentLink))
  let revealLink = $state(false)
  let copied = $state(false)
  let phraseCopied = $state(false)
  let heading: HTMLHeadingElement
  onMount(() => heading.focus({ preventScroll: inline }))
  let field: HTMLInputElement
  let phrase: HTMLSpanElement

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
      field.focus()
      field.select()
    }
  }

  async function copyPhrase() {
    try {
      await navigator.clipboard.writeText(issued.passphrase)
      phraseCopied = true
    } catch {
      phraseCopied = false
      const range = document.createRange()
      range.selectNodeContents(phrase)
      const selection = window.getSelection()
      selection?.removeAllRanges()
      selection?.addRange(range)
    }
  }
</script>

<div
  class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-5"
  data-testid="onboard-enrollment-result"
>
  {#if inline}
    {#each issued.accounts as account, index (index)}
      <div class="issued-account" data-testid="onboard-issued-account">
        <span>{vault.t(I18N_KEYS.AddDeviceAccountLabel)}</span>
        <strong>{account.email}</strong>
      </div>
    {/each}
  {/if}
  <div class="handoff" class:with-qr={fitsQr}>
    {#if fitsQr}
      <div class="qr">
        <EnrollmentQrCode
          {enrollmentLink}
          dense
          label={vault.t(I18N_KEYS.AddDeviceQrLabel)}
          loadingLabel={vault.t(I18N_KEYS.OnboardDeviceGeneratingQr)}
        />
      </div>
    {/if}
    <div class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3">
      <svelte:element
        this={inline ? 'h3' : 'h2'}
        bind:this={heading}
        tabindex="-1"
        class={inline
          ? 'font-semibold'
          : 'text-xl font-semibold tracking-tight'}
        data-testid="onboard-receipt-heading"
      >
        {vault.t(
          inline
            ? I18N_KEYS.FirstRunGuideLinkReady
            : I18N_KEYS.AddDeviceOpenTitle,
        )}
      </svelte:element>
      {#if inline}<p class="text-sm">
          {vault.t(I18N_KEYS.AddDeviceOpenTitle)}
        </p>{/if}
      <p
        class="text-sm text-muted-foreground"
        data-testid="onboard-handoff-method"
      >
        {#if fitsQr}
          {vault.t(I18N_KEYS.AddDeviceOpenScan)}
        {:else}
          <span data-testid="onboard-qr-too-long"
            >{vault.t(I18N_KEYS.AddDeviceQrTooLong)}</span
          >
        {/if}
      </p>
      <div class="flex flex-wrap items-center gap-x-4">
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
        {#if inline}
          <a
            class="device-setup-secondary inline-flex min-h-11 w-fit items-center underline underline-offset-4"
            data-testid="onboard-open-link"
            href={enrollmentLink}
            target="_blank"
            rel="noopener noreferrer">{vault.t(I18N_KEYS.ReceiverOpenLink)}</a
          >
        {/if}
        <p class="text-xs text-muted-foreground">{manualJoin}</p>
      </div>
    </div>
  </div>
  <div class="grid gap-2 border-t border-border pt-4">
    <p class="text-sm">{vault.t(I18N_KEYS.AddDeviceOpenPassphrase)}</p>
    <div
      class="flex flex-wrap items-center justify-between gap-x-3 border border-border bg-background px-3 py-2"
    >
      <span
        bind:this={phrase}
        class="nk-passphrase min-w-0 break-all"
        data-testid="onboard-passphrase-display">{issued.passphrase}</span
      >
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
    {#if !inline}
      {#each issued.accounts as account, index (index)}
        <p class="break-words text-sm">{accountInstruction(account)}</p>
      {/each}
    {/if}
    <p class="text-sm text-muted-foreground">
      {vault.t(I18N_KEYS.AddDeviceOpenJoin)}
    </p>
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
  <span hidden aria-hidden="true" data-testid="onboard-link"
    >{enrollmentLink}</span
  >
</div>

<style>
  .issued-account {
    display: grid;
    gap: 0.125rem;
    min-width: 0;
    border: 1px solid var(--setup-rule);
    padding: 0.5rem 0.875rem;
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
    align-items: center;
    gap: clamp(1rem, 3vw, 2rem);
  }
  .with-qr {
    grid-template-columns: minmax(0, 15rem) minmax(0, 1fr);
  }
  .qr {
    width: 100%;
    max-width: 15rem;
    justify-self: center;
  }
  [hidden] {
    display: none;
  }
  @media (max-width: 38rem) {
    .with-qr {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
