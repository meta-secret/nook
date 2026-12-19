<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { NookKeyringSetupState } from '$app-wasm'
  import {
    Check,
    ChevronRight,
    Fingerprint,
    KeyRound,
    Lock,
    Cloud,
    PanelsTopLeft,
    Plus,
    TextCursorInput,
    Vault,
  } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'
  import { Button } from '../ui/button'
  import { WelcomeHeader } from '../app/welcome-header.svelte'
  import MobileChoicePage from '../mobile-shell/MobileChoicePage.svelte'
  import { focusAfterRender } from './focus-after-render'
  import { KeyringCards } from '../keyrings/keyring-cards.svelte'
  import {
    KeyringCardStatus,
    KeyringVaultRowState,
    type KeyringLocalVault,
  } from '../keyrings/keyring-card-model'
  import { KeyringDirectoryLoadKind } from '../devices-access/keyring-directory-view'
  import './device-setup-layout.css'

  let {
    vault,
    selectedStoreId,
    busy,
    passphrase,
    onOpenVault,
    onNewKeyring,
    onJoinKeyring,
    onUseKeyring,
    onUnlock,
    onLock,
    onNewVault,
    onManageAll,
    onVisibility,
    picking = $bindable(false),
  }: {
    vault: VaultState
    selectedStoreId: string
    busy: boolean
    passphrase: boolean
    onOpenVault: (storeId: string) => void
    onNewKeyring: () => void
    onJoinKeyring: () => void
    onUseKeyring: (keyringId: string) => void
    onUnlock: () => void
    onLock: () => void
    onNewVault: () => void
    onManageAll: () => void
    picking?: boolean
    onVisibility?: (shown: boolean) => void
  } = $props()

  onMount(() => {
    onVisibility?.(true)
    return () => onVisibility?.(false)
  })
  const header = WelcomeHeader.current()
  const directory = new KeyringCards(untrack(() => vault))
  const projection = $derived(directory.projection)
  const cards = $derived(projection.cards)
  const current = $derived(cards.find((card) => card.current))
  const otherKeyrings = $derived(
    cards.some((card) => card.status === KeyringCardStatus.Inactive),
  )
  const unlocked = $derived(current?.status === KeyringCardStatus.Unlocked)
  const disabled = $derived(busy || vault.keyringTransitionPending)
  const ready = $derived(
    directory.loader.state.kind === KeyringDirectoryLoadKind.Ready,
  )
  const choices = $derived.by(() => {
    const local: KeyringLocalVault[] = cards.flatMap((card) =>
      card.vaults.filter((row) => row.state === KeyringVaultRowState.Available),
    )
    return local.concat(projection.unlistedVaults)
  })
  const hasRemoteOrPending = $derived(
    cards.some(
      (card) =>
        card.status === KeyringCardStatus.Elsewhere ||
        card.setupState === NookKeyringSetupState.Provisional ||
        card.vaults.some(
          (row) => row.state === KeyringVaultRowState.Unavailable,
        ),
    ) ||
      (directory.loader.state.kind === KeyringDirectoryLoadKind.Ready &&
        directory.loader.state.view.keyrings.some(
          (entry) => entry.pendingJoin,
        )),
  )
  let chosen = $state('')
  const selected = $derived.by(() => {
    const requested = choices.find(
      (row) => row.storeId === (chosen || selectedStoreId),
    )
    if (choices.length !== 1) return requested
    return choices[0]
  })
  const needsChoice = $derived(!selected && (choices.length > 0 || !current))
  const multiple = $derived(choices.length > 1)
  const optionsLabel = $derived(
    vault.t(
      multiple
        ? selected
          ? I18N_KEYS.CommonSwitchVault
          : I18N_KEYS.WorkspaceReturningSwitch
        : I18N_KEYS.SettingsMoreOptions,
    ),
  )
  const title = $derived(
    selected
      ? selected.label
      : multiple
        ? vault.t(I18N_KEYS.LoginVaultPickerTitle)
        : vault.t(
            unlocked
              ? I18N_KEYS.WorkspaceSectionVaults
              : I18N_KEYS.WorkspaceReturningKeyring,
          ),
  )

  // Only Back from recovery mounts this screen with the choices already open.
  // The lock transition may keep the launcher disabled during that first render.
  let restoreEpoch: number | false = untrack(() => picking ? vault.sessionEpoch : false)

  function restoreRecovery(button: HTMLButtonElement): void {
    if (restoreEpoch === false) return
    void tick().then(() => {
      if (!button.isConnected || button.disabled || !picking) return
      if (restoreEpoch !== vault.sessionEpoch) return
      restoreEpoch = false
      const heading = button.closest('.nk-phone-choice')?.querySelector('h1')
      if (document.activeElement === document.body || document.activeElement === heading)
        button.focus()
    })
  }

  function closeOptions(): void {
    restoreEpoch = false
    picking = false
    void focusAfterRender('mobile-returning-switch')
  }

  function selectVault(storeId: string): void {
    chosen = storeId
    picking = false
    void focusAfterRender('returning-title')
  }

  function act(action: () => void) {
    picking = false
    action()
  }
  function open() {
    if (disabled || !ready) return
    if (selected) return onOpenVault(selected.storeId)
    if (unlocked) onNewVault()
    else onUnlock()
  }
</script>

<div
  class="device-setup-layout"
  class:returning-options={picking}
  {@attach header?.attachReturning}
>
  {#if !picking}
    <section
      class="device-setup-layout setup-page returning"
      data-testid="mobile-returning-vault"
      aria-labelledby="returning-title"
    >
      <div class="composition">
        <svg
          class="seal"
          viewBox="0 0 160 160"
          fill="none"
          stroke="currentColor"
          aria-hidden="true"
        >
          <circle
            cx="80"
            cy="80"
            r="74"
            stroke-width="3"
            stroke-dasharray="0.1 7.65"
            stroke-linecap="round"
            opacity=".4"
          />
          <circle cx="80" cy="80" r="60" stroke-width="1.5" opacity=".24" />
          {#each [0, 90, 180, 270] as angle (angle)}
            <path
              d="M80 13v13"
              transform="rotate({angle} 80 80)"
              stroke-width="2"
            />
          {/each}
          <path
            d={unlocked
              ? 'M60 71V58a20 20 0 0 1 40 0'
              : 'M60 71V58a20 20 0 0 1 40 0v13'}
            stroke-width="6"
          />
          <path d="M48 68h56l8 8v32l-8 8H56l-8-8Z" fill="currentColor" />
          <path
            d="M77 94a7 7 0 1 1 6 0v9h-6Z"
            fill="var(--background)"
            stroke="none"
          />
        </svg>
        {#if directory.loader.state.kind === KeyringDirectoryLoadKind.Failed}
          <p role="alert">
            {vault.t(I18N_KEYS.FirstRunUnlockDeviceReadFailed)}
          </p>
          <Button variant="setup" onclick={() => void directory.loader.reload()}
            >{vault.t(I18N_KEYS.FirstRunConnectRetry)}</Button
          >
        {:else if !ready}
          <p role="status">{vault.t(I18N_KEYS.CommonLoading)}</p>
        {:else}
          <h1 id="returning-title" tabindex="-1">{title}</h1>
          <p class="method">
            {#if !selected && choices.length}
              {vault.t(I18N_KEYS.WorkspaceReturningSelect)}
            {:else if unlocked}
              {vault.t(I18N_KEYS.WorkspaceStatusUnlocked)}
            {:else if selected}
              {vault.t(
                passphrase
                  ? I18N_KEYS.WorkspaceReturningPassphrase
                  : I18N_KEYS.WorkspaceReturningPasskey,
              )}
            {:else}
              {vault.t(I18N_KEYS.WorkspaceReturningEmpty)}
            {/if}
          </p>
          {#if !unlocked && selected}<span class="sr-only"
              >{vault.t(I18N_KEYS.WorkspaceReturningLocked)}</span
            >{/if}
          {#if vault.sessionExpiredByIdle}
            <p
              role="status"
              data-testid="login-session-expired"
              class="mb-4 text-sm"
            >
              {vault.t(I18N_KEYS.SessionExpiredIdle)}
            </p>
          {/if}
          {#if !busy && vault.errorMsg}
            <p
              role="alert"
              data-testid="setup-unlock-error"
              class="mb-4 text-sm text-destructive"
            >
              {vault.errorMsg}
            </p>
          {/if}
          {#if !needsChoice}
            <Button
              variant="setup"
              class="setup-primary-lead flex w-full items-center justify-center gap-2.5"
              {disabled}
              onclick={open}
              data-testid={unlocked
                ? 'mobile-returning-open'
                : 'mobile-returning-unlock'}
            >
              {#if unlocked}
                <Vault aria-hidden="true" />{vault.t(
                  selected
                    ? I18N_KEYS.WorkspaceVaultPanelOpen
                    : I18N_KEYS.WorkspaceNewVault,
                )}
              {:else}
                {#if passphrase}<TextCursorInput
                    aria-hidden="true"
                  />{:else}<Fingerprint aria-hidden="true" />{/if}
                {vault.t(I18N_KEYS.WorkspaceUnlock)}
              {/if}
            </Button>
          {/if}
          <Button
            variant={needsChoice ? 'setup' : 'plain'}
            class={needsChoice
              ? 'setup-primary-lead flex w-full items-center justify-center gap-2'
              : 'switch'}
            id="mobile-returning-switch"
            data-testid="mobile-returning-switch"
            {disabled}
            onclick={() => (picking = true)}
          >
            {optionsLabel}
            <ChevronRight size={16} aria-hidden="true" />
          </Button>
        {/if}
      </div>
    </section>
  {:else}
    <MobileChoicePage
      title={optionsLabel}
      backLabel={vault.t(I18N_KEYS.CommonBack)}
      testId="mobile-returning-sheet"
      onClose={closeOptions}
    >
      {#if multiple || (unlocked && selected)}
        <div
          class="grid"
          role="group"
          aria-label={vault.t(I18N_KEYS.WorkspaceSectionVaults)}
        >
          {#if otherKeyrings}
            <h3 class="mb-2 text-sm font-medium text-muted-foreground">
              {vault.t(I18N_KEYS.WorkspaceSectionVaults)}
            </h3>
          {/if}
          {#if multiple}
            {#each choices as row (row.storeId)}
              <Button
                variant="plain"
                class="nk-phone-row"
                data-testid="mobile-returning-vault-option"
                aria-pressed={selected?.storeId === row.storeId}
                {disabled}
                onclick={() => selectVault(row.storeId)}
              >
                <Vault size={18} aria-hidden="true" /><span
                  class="min-w-0 flex-1 break-words">{row.label}</span
                >
                {#if selected?.storeId === row.storeId}<Check
                    size={18}
                    aria-hidden="true"
                  />{/if}
              </Button>
            {/each}
          {/if}
          {#if unlocked}
            <Button
              variant="plain"
              class="nk-phone-row"
              {disabled}
              onclick={() => act(onNewVault)}
              ><Plus size={18} aria-hidden="true" />{vault.t(
                I18N_KEYS.WorkspaceNewVault,
              )}</Button
            >
          {/if}
        </div>
      {/if}
      <div class="grid">
        <Button
          variant="plain"
          class="nk-phone-row"
          {disabled}
          {@attach disabled ? () => {} : restoreRecovery}
          id="mobile-returning-recover"
          data-testid="mobile-keyring-join"
          onclick={() => act(onJoinKeyring)}
          ><Cloud size={18} aria-hidden="true" />{vault.t(
            I18N_KEYS.WorkspaceReturningRecover,
          )}</Button
        >
        {#if hasRemoteOrPending}
          <Button
            variant="plain"
            class="nk-phone-row"
            {disabled}
            data-testid="mobile-returning-manage-all"
            onclick={() => act(onManageAll)}
          >
            <PanelsTopLeft size={18} aria-hidden="true" />
            {vault.t(I18N_KEYS.WorkspaceReturningManage)}
          </Button>
        {/if}
        {#if unlocked}
          <Button
            variant="plain"
            class="nk-phone-row"
            {disabled}
            onclick={() => act(onLock)}
            ><Lock size={18} aria-hidden="true" />{vault.t(
              I18N_KEYS.WorkspaceLock,
            )}</Button
          >
        {/if}
      </div>
      <details class="separate">
        <summary data-testid="mobile-returning-separate">
          <KeyRound size={18} aria-hidden="true" />
          <span class="flex-1"
            >{vault.t(I18N_KEYS.WorkspaceMobileSeparateKeys)}</span
          >
          <ChevronRight size={16} aria-hidden="true" />
        </summary>
        <p class="mt-2 mb-3 text-sm text-muted-foreground">
          {vault.t(I18N_KEYS.WorkspaceMobileSeparateHint)}
        </p>
        {#if otherKeyrings}
          <div
            class="grid"
            role="group"
            aria-label={vault.t(I18N_KEYS.WorkspaceReturningKeys)}
          >
            <h3 class="mb-2 text-sm font-medium text-muted-foreground">
              {vault.t(I18N_KEYS.WorkspaceReturningKeys)}
            </h3>
            {#each cards as card (card.keyringId)}
              {#if card.status === KeyringCardStatus.Inactive}
                <Button
                  variant="plain"
                  class="nk-phone-row"
                  {disabled}
                  data-testid="mobile-returning-keyring-option"
                  onclick={() => act(() => onUseKeyring(card.keyringId))}
                >
                  <KeyRound size={18} aria-hidden="true" />{card.label ||
                    vault.t(I18N_KEYS.WorkspaceIdentityFallback)}
                </Button>
              {/if}
            {/each}
          </div>
        {/if}
        <Button
          variant="plain"
          class="nk-phone-row"
          {disabled}
          data-testid="mobile-keyring-create"
          onclick={() => act(onNewKeyring)}
          ><Plus size={18} aria-hidden="true" />{vault.t(
            I18N_KEYS.WorkspaceMobileCreateKeys,
          )}</Button
        >
      </details>
    </MobileChoicePage>
  {/if}
</div>

<style>
  :global(.nk-stage.phone-welcome > .app-shell-content):has(
    .returning-options
  ) {
    padding: 0;
    width: 100%;
  }
  .separate {
    border-top: 1px dotted var(--border);
  }
  .separate summary {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    min-height: 3rem;
    cursor: pointer;
    font-weight: 550;
    list-style: none;
  }
  .separate summary::-webkit-details-marker {
    display: none;
  }
  .separate summary:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
  .separate[open] summary :global(svg:last-child) {
    transform: rotate(90deg);
  }
  .device-setup-layout :global(.nk-phone-row) {
    min-width: 0;
    height: auto;
    white-space: normal;
    overflow-wrap: anywhere;
    justify-content: flex-start;
  }
  .returning {
    justify-content: center;
    padding-top: 1.5rem;
  }
  .composition {
    width: min(100%, 22rem);
    margin-inline: auto;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    justify-items: center;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .seal {
    width: clamp(6rem, 19svh, 10rem);
    margin-bottom: clamp(1.25rem, 4svh, 2.5rem);
  }
  h1 {
    font-size: clamp(1.75rem, 8vw, 2.25rem);
    line-height: 1.12;
    font-weight: 650;
    letter-spacing: -0.035em;
  }
  .method {
    color: var(--muted-foreground);
    margin: 0.875rem 0 clamp(1.75rem, 5svh, 3rem);
    text-wrap: balance;
  }
  .composition :global(.switch) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    min-height: 2.875rem;
    width: 100%;
    border: 1px dotted var(--muted-foreground);
    border-radius: var(--button-radius-compact);
    padding: 0.625rem 0.75rem;
    margin-top: 0.75rem;
    color: var(--muted-foreground);
    font-size: 0.9375rem;
  }
  .composition :global(.switch:hover) {
    background: var(--accent);
    color: var(--foreground);
  }
  .composition :global(.switch:focus-visible) {
    outline: 2px solid var(--ring);
    outline-offset: 2px;
  }
</style>
