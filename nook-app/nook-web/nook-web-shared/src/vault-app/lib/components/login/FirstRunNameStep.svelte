<!--
Setup names the new keyring and explains who can read that name if it syncs.
A keyring kept on this browser asks next whether to create a first vault.
-->
<script lang="ts">
  import { WelcomeHeader } from '$lib/components/app/welcome-header.svelte'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { RefreshCw } from '@lucide/svelte'
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import FirstRunBackLink from './FirstRunBackLink.svelte'
  import FirstRunMilestone from './FirstRunMilestone.svelte'
  import type { VaultState } from '$lib/vault.svelte'
  import { FirstRunActions } from '$lib/vault/first-run'
  import { FirstRunPlace, FirstRunSyncSource } from '$lib/vault/state/ui.svelte'

  let { vault }: { vault: VaultState } = $props()

  const header = WelcomeHeader.current()
  const actions = $derived(new FirstRunActions(vault))
  let name = $state('')
  // An empty field takes the suggested name, so one click is enough.
  const label = $derived(
    name.trim() || vault.t(I18N_KEYS.FirstRunNamePlaceholder),
  )
  const onProvider = $derived(
    vault.firstRunPlace === FirstRunPlace.SyncProvider,
  )
  const syncSource = $derived(actions.syncSource())
  const where = $derived.by(() => {
    switch (vault.firstRunPlace) {
      case FirstRunPlace.ThisBrowser:
        return vault.t(I18N_KEYS.FirstRunNameOnBrowser)
      case FirstRunPlace.SyncProvider:
        return providerPlace()
    }
  })

  /** The sync provider the keyring is kept on, as the line names it. */
  function providerPlace(): string {
    switch (syncSource) {
      case FirstRunSyncSource.GoogleDrive:
        return vault.t(I18N_KEYS.FirstRunNameOnProvider)
      case FirstRunSyncSource.S3: {
        const request: Parameters<typeof vault.t>[0] = {
          key: I18N_KEYS.FirstRunNameOnS3,
          replacements: { location: vault.stagedProviderLabel() },
        }
        return vault.t(request)
      }
    }
  }
</script>

<section
  class="setup-page mx-auto grid w-full min-w-0 max-w-md gap-5 pt-4 sm:py-10"
  {@attach header?.attach}
  data-testid="first-run-name-step"
>
  <FirstRunBackLink
    {vault}
    testId="first-run-name-back"
    disabled={vault.isVerifying}
    onBack={() => actions.backFromKeyring()}
  />

  <div class="space-y-2 text-start">
    <h1
      class="text-2xl leading-tight font-semibold tracking-[-0.02em] text-foreground"
    >
      {vault.t(I18N_KEYS.FirstRunNameTitle)}
    </h1>
    <FirstRunMilestone visible label={where} />
    <p class="text-sm text-pretty text-muted-foreground">
      {vault.t(I18N_KEYS.FirstRunKeyringExplanation)}
    </p>
    <p
      id="first-run-keyring-name-visibility"
      class="text-sm text-pretty text-muted-foreground"
    >
      {vault.t(
        onProvider
          ? I18N_KEYS.FirstRunNameBody
          : I18N_KEYS.FirstRunLocalNameVisibility,
      )}
    </p>
  </div>

  <form
    class="flex flex-col gap-2 sm:flex-row"
    onsubmit={(event) => {
      event.preventDefault()
      void actions.createNamed(label)
    }}
  >
    <Label variant="sr-only" for="first-vault-name">
      {vault.t(I18N_KEYS.FirstRunNameLabel)}
    </Label>
    <Input
      id="first-vault-name"
      type="text"
      variant="compact"
      class="h-12 min-w-0 text-base placeholder:text-muted-foreground sm:flex-1"
      placeholder={vault.t(I18N_KEYS.FirstRunNamePlaceholder)}
      maxlength={64}
      autocomplete="off"
      aria-describedby="first-run-keyring-name-visibility"
      data-testid="first-run-keyring-name-input"
      bind:value={name}
      disabled={vault.isVerifying}
    />
    <Button
      type="submit"
      class="min-h-12 shrink-0 whitespace-normal"
      disabled={vault.isVerifying}
      data-testid="first-run-keyring-create-btn"
    >
      {#if vault.isVerifying}
        <RefreshCw class="size-4 animate-spin" />
      {/if}
      {vault.t(I18N_KEYS.FirstRunNameCreate)}
    </Button>
  </form>
</section>
