<script lang="ts">
  import { Check, Copy, Ellipsis } from '@lucide/svelte'
  import { onMount, type Snippet } from 'svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import SetupCloudMark from '../login/SetupCloudMark.svelte'
  import { SetupCloudBrand } from '../login/setup-cloud-service'
  import { enrollmentBrowser } from '$lib/enrollment/code'
  import { EnrollmentQrPresentation } from '$lib/enrollment/qr'
  import { CopiedInviteField } from './invite-row-state'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault, account, inviteCode, done, copied, copyAddress, notice, moreOpen, toggleMore,
  }: {
    vault: VaultState
    account: string
    inviteCode: Snippet
    done: Snippet
    copied: CopiedInviteField
    copyAddress: (address: string) => Promise<void>
    notice: Snippet
    moreOpen: boolean
    toggleMore: () => void
  } = $props()

  // This QR only opens the public join page. The invitation stays private.
  const address = enrollmentBrowser.getJoinAddress()
  const qr = address && EnrollmentQrPresentation.fits(address)
    ? EnrollmentQrPresentation.inviteSymbol(address)
    : false
  let heading: HTMLHeadingElement
  onMount(() => heading.focus())
</script>

<section data-testid="drive-join-steps">
  <h2 bind:this={heading} tabindex="-1" data-testid="drive-join-steps-title">
    {vault.t(I18N_KEYS.AddDeviceDriveReady)}
  </h2>
  <h3>{vault.t(I18N_KEYS.AddDeviceDriveOtherDevice)}</h3>
  <ol>
    <li>
      <span aria-hidden="true">1</span>
      <div class:with-qr={Boolean(qr)}>
        <strong>{vault.t(I18N_KEYS.AddDeviceDriveOpenNook)}</strong>
        {#if address}
          <div class="address">
            <bdi class="select-all" data-testid="drive-join-address">{address}</bdi>
            <button
              type="button"
              aria-label={vault.t(copied === CopiedInviteField.Address ? I18N_KEYS.AddDeviceCopied : I18N_KEYS.AddDeviceDriveCopyAddress)}
              data-testid="drive-copy-join-address"
              onclick={() => address && copyAddress(address)}
            >
              {#if copied === CopiedInviteField.Address}
                <Check size={16} aria-hidden="true" />
              {:else}
                <Copy size={16} aria-hidden="true" />
              {/if}
            </button>
          </div>
          {#if qr}
            <svg
              role="img"
              data-testid="drive-join-qr"
              aria-label={vault.t(I18N_KEYS.AddDeviceDriveAddressQr)}
              viewBox="0 0 {qr.size} {qr.size}"
            >
              <path d={qr.path} fill="black" />
            </svg>
          {/if}
          {#if copied === CopiedInviteField.AddressFailed}
            <p role="status">{vault.t(I18N_KEYS.AddDeviceDriveCopyAddressFailed)}</p>
          {/if}
        {:else}
          <p class="manual">{vault.t(I18N_KEYS.AddDeviceDriveChooseJoin)}</p>
        {/if}
      </div>
    </li>
    <li>
      <span aria-hidden="true">2</span>
      <div>
        <strong>{vault.t(I18N_KEYS.AddDeviceDriveSignIn)}</strong>
        <div class="account">
          <SetupCloudMark brand={SetupCloudBrand.Drive} />
          <bdi data-testid="onboard-passphrase-guidance">{account}</bdi>
        </div>
      </div>
    </li>
    <li>
      <span aria-hidden="true">3</span>
      <div>
        <strong>{vault.t(I18N_KEYS.AddDeviceDriveEnterCode)}</strong>
        <div class="code">{@render inviteCode()}</div>
      </div>
    </li>
  </ol>
  {@render notice()}
  <p class="hint">{vault.t(I18N_KEYS.AddDeviceDriveKeepOpen)}</p>
  <div class="actions">
    {@render done()}
    <button
      type="button"
      aria-label={vault.t(I18N_KEYS.SettingsMoreOptions)}
      aria-expanded={moreOpen}
      data-testid="drive-invite-more"
      onclick={toggleMore}
    >
      <Ellipsis size={24} aria-hidden="true" />
    </button>
  </div>
</section>

<style>
  section {
    --soft: color-mix(in srgb, currentColor 73%, transparent);
    --line: color-mix(in srgb, currentColor 32%, transparent);
    --qr-size: 84px;
    color: var(--setup-ink, var(--foreground));
    text-align: start;
    font-size: 15px;
    line-height: 1.4;
  }
  h2 {
    font-size: 25px;
    font-weight: 650;
    letter-spacing: -0.04em;
    line-height: 32px;
    outline: none;
    scroll-margin-top: 4rem;
  }
  h3 {
    font-size: 16px;
    font-weight: 500;
    color: var(--soft);
    margin: 4px 0 21px;
  }
  li {
    display: grid;
    grid-template-columns: 28px minmax(0, 1fr);
    position: relative;
    gap: 13px;
    align-items: start;
    padding-bottom: 22px;
  }
  li:not(:last-child)::after {
    content: '';
    position: absolute;
    top: 33px;
    bottom: 5px;
    left: 13px;
    border-left: 2px dotted var(--line);
  }
  li > span {
    height: 28px;
    border-radius: 50%;
    border: 1px solid var(--line);
    background: color-mix(in srgb, currentColor 4%, transparent);
    display: grid;
    place-items: center;
    font-size: 13px;
    font-weight: 600;
  }
  strong {
    display: block;
    font-size: 16px;
    font-weight: 600;
    line-height: 28px;
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--line);
    border-radius: 4px;
    min-height: 44px;
    min-width: 44px;
    cursor: pointer;
  }
  button:hover {
    background: color-mix(in srgb, currentColor 6%, transparent);
  }
  .with-qr {
    position: relative;
    padding-inline-end: calc(var(--qr-size) + 10px);
  }
  .with-qr > svg {
    width: var(--qr-size);
    height: var(--qr-size);
    position: absolute;
    inset-inline-end: 0;
    top: 0;
    background: white;
    border-radius: 3px;
    shape-rendering: crispEdges;
  }
  .address, .account {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 4px;
    font-size: 14px;
  }
  bdi {
    overflow-wrap: anywhere;
    min-width: 0;
  }
  .account {
    color: var(--soft);
    gap: 8px;
    font-size: 15px;
  }
  .account :global(svg) {
    width: 20px;
    height: 20px;
    flex: none;
  }
  .manual {
    margin-top: 5px;
    font-size: 14px;
    color: var(--soft);
  }
  .code {
    margin-top: 8px;
  }
  .code :global(.passphrase > .block) {
    flex-direction: row;
    align-items: center;
    gap: 10px;
    background: color-mix(in srgb, currentColor 4%, transparent);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 13px;
    color: inherit;
  }
  .code :global(code) {
    font-size: 16px;
  }
  .code :global(.phrase-field .phrase-copy) {
    border-color: var(--line);
    border-radius: 4px;
    padding-inline: 12px;
    color: inherit;
    font-size: 14px;
  }
  .hint {
    padding-bottom: 20px;
    color: var(--soft);
    font-size: 14px;
    line-height: 21px;
    text-wrap: pretty;
  }
  .actions {
    display: flex;
    gap: 12px;
    padding-top: 18px;
    border-top: 1px solid color-mix(in srgb, currentColor 17%, transparent);
  }
  .actions > :global(button:first-child) {
    flex: 1;
    font-size: 15px;
    font-weight: 500;
    border: 1px solid color-mix(in srgb, currentColor 55%, transparent);
    border-radius: 4px;
    color: inherit;
    background: transparent;
  }
  .actions > button:last-child {
    color: var(--soft);
    min-width: 54px;
  }
  @media (max-width: 400px) {
    section { --qr-size: 65px; }
    .address { font-size: 13px; gap: 6px; }
    li { padding-bottom: 15px; }
    h3 { margin-bottom: 13px; }
    .code :global(.passphrase > .block) { padding: 10px; }
    .code :global(code) { font-size: 15px; }
    .actions { padding-top: 12px; }
    .hint { padding-bottom: 13px; }
  }
  @container passphrase (width < 17rem) {
    .code :global(.passphrase > .block) {
      flex-direction: column;
      align-items: stretch;
    }
  }
</style>
