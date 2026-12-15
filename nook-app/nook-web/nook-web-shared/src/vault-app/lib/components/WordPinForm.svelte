<script lang="ts">
  import { onMount } from 'svelte'
  import type { NookWordPinSetup } from '$app-wasm'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { InputOwnership } from '$lib/components/ui/input/input-ownership'
  import { Label } from '$lib/components/ui/label'
  import type { VaultState } from '$lib/vault.svelte'
  import {
    DeviceProtectionActions,
    WordPinOperation,
    type WordPinRequest,
  } from '$lib/vault/device-protection.svelte'

  let { vault, operation, initializeSession, onSubmit, onCancel }: {
    vault: VaultState
    operation: WordPinOperation
    initializeSession: boolean
    onSubmit: (request: WordPinRequest) => Promise<void>
    onCancel: () => void
  } = $props()

  const field = $props.id()
  let setup = $state.raw<NookWordPinSetup | false>(false)
  let revealing = $state(true)
  let active = true
  let input: HTMLInputElement | false = false
  const enrolling = $derived(operation === WordPinOperation.Enroll)

  function clear(): void {
    if (input) input.value = ''
    if (setup) setup.free()
    setup = false
  }

  function cancel(): void {
    active = false
    clear()
    onCancel()
  }

  function hide(): void {
    if (document.hidden) {
      if (enrolling && !vault.isVerifying) cancel()
      else clear()
    }
  }

  async function generate(): Promise<void> {
    try {
      const result = await new DeviceProtectionActions(vault).beginWordPin()
      if (!active) {
        if (result.isOk()) result.value.free()
        return
      }
      if (result.isOk()) {
        setup = result.value
        return
      }
    } catch {
      if (!active) return
    }
    cancel()
    vault.errorMsg = vault.t(I18N_KEYS.DeviceProtectionWordPinSetupFailed)
  }

  onMount(() => {
    if (enrolling) void generate()
    return () => {
      active = false
      clear()
    }
  })

  function attachInput(node: HTMLInputElement) {
    input = node
    node.focus()
    return () => {
      node.value = ''
      if (input === node) input = false
    }
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    if (!input || vault.isVerifying) return
    const pin = input.value
    input.value = ''
    if (operation === WordPinOperation.Enroll) {
      if (!setup) return
      const request: WordPinRequest = { operation, setup, pin, initializeSession }
      setup = false
      await onSubmit(request)
      if (active) onCancel()
    } else {
      const request: WordPinRequest = { operation, pin, initializeSession }
      await onSubmit(request)
      if (input) input.focus()
    }
  }
</script>

<svelte:document onvisibilitychange={hide} />

<div class="grid min-w-0 gap-3">
  <h2 class="text-center text-lg font-semibold">
    {vault.t(I18N_KEYS.DeviceProtectionWordPinTitle)}
  </h2>
  {#if enrolling}
    <p class="text-sm text-muted-foreground">
      {vault.t(I18N_KEYS.DeviceProtectionWordPinDescription)}
    </p>
  {/if}
  {#if enrolling && !setup}
    <p role="status">{vault.t(vault.isVerifying
      ? I18N_KEYS.DeviceProtectionWordPinBusy
      : I18N_KEYS.CommonLoading)}</p>
  {:else if setup && revealing}
    <p
      class="rounded-md border bg-muted p-4 text-lg leading-relaxed font-medium break-words"
      data-testid="device-protection-word-pin-words"
      translate="no"
      dir="ltr"
    >{setup.words()}</p>
    <Button
      data-testid="device-protection-word-pin-continue"
      onclick={() => revealing = false}
    >{vault.t(I18N_KEYS.DeviceProtectionWordPinContinue)}</Button>
  {:else}
    <form class="grid gap-3" onsubmit={submit} autocomplete="off">
      <Label for={field}>{vault.t(I18N_KEYS.DeviceProtectionWordPinInput)}</Label>
      <Input
        id={field}
        type="password"
        ownership={InputOwnership.DOM}
        {@attach attachInput}
        autocomplete="off"
        autocapitalize="none"
        spellcheck={false}
        disabled={vault.isVerifying}
        data-testid="device-protection-word-pin-input"
      />
      <Button
        type="submit"
        disabled={vault.isVerifying}
        data-testid={enrolling ? 'device-protection-word-pin-confirm' : 'device-protection-word-pin-unlock'}
      >
        {vault.t(vault.isVerifying
          ? I18N_KEYS.DeviceProtectionWordPinBusy
          : enrolling ? I18N_KEYS.DeviceProtectionWordPinConfirm : I18N_KEYS.DeviceProtectionWordPinUnlock)}
      </Button>
    </form>
  {/if}
  {#if enrolling}
    <Button variant="ghost" disabled={vault.isVerifying} onclick={cancel}
      data-testid="device-protection-word-pin-cancel">
      {vault.t(I18N_KEYS.DeviceProtectionWordPinCancel)}
    </Button>
  {/if}
</div>
