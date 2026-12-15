<script lang="ts">
  import { onMount } from 'svelte'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'
  import { WordPinStage, type WordPinFormState } from './word-pin-state'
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
  const input = new FormControlFocus<HTMLInputElement>()
  const enrolling = $derived(operation === WordPinOperation.Enroll)
  let stage = $state.raw<WordPinFormState>({ kind: WordPinStage.Generating })

  function close(): void {
    const node = input.ref
    if (node) node.value = ''
    const previous = stage
    stage = { kind: WordPinStage.Closed }
    switch (previous.kind) {
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
        previous.setup.free()
        return
      case WordPinStage.Generating:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
      case WordPinStage.Closed:
        return
    }
  }

  function cancel(): void {
    close()
    onCancel()
  }

  function hide(): void {
    if (!document.hidden) return
    switch (stage.kind) {
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
        return cancel()
      case WordPinStage.Unlocking: {
        const node = input.ref
        if (node) node.value = ''
        return
      }
      case WordPinStage.Submitting:
      case WordPinStage.Closed:
        return
    }
  }

  async function generate(): Promise<void> {
    try {
      const result = await new DeviceProtectionActions(vault).beginWordPin()
      if (result.isOk()) {
        switch (stage.kind) {
          case WordPinStage.Generating:
            stage = { kind: WordPinStage.Revealing, setup: result.value }
            return
          case WordPinStage.Closed:
          case WordPinStage.Revealing:
          case WordPinStage.Confirming:
          case WordPinStage.Submitting:
          case WordPinStage.Unlocking:
            result.value.free()
            return
        }
      }
    } catch {
      // The presentation never retains the native error.
    }
    if (stage.kind === WordPinStage.Closed) return
    cancel()
    vault.errorMsg = vault.t(I18N_KEYS.DeviceProtectionWordPinSetupFailed)
  }

  onMount(() => {
    switch (operation) {
      case WordPinOperation.Enroll:
        void generate()
        break
      case WordPinOperation.Unlock:
        stage = { kind: WordPinStage.Unlocking }
        break
    }
    return close
  })

  function confirmWords(): void {
    if (stage.kind === WordPinStage.Revealing)
      stage = { kind: WordPinStage.Confirming, setup: stage.setup }
  }

  function attachInput(node: HTMLInputElement) {
    const detach = input.attach(node)
    node.focus()
    return () => {
      node.value = ''
      detach?.()
    }
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    const node = input.ref
    if (!node || vault.isVerifying) return
    const pin = node.value
    node.value = ''
    switch (stage.kind) {
      case WordPinStage.Confirming: {
        const request: WordPinRequest = {
          operation: WordPinOperation.Enroll,
          setup: stage.setup,
          pin,
          initializeSession,
        }
        stage = { kind: WordPinStage.Submitting }
        await onSubmit(request)
        onCancel()
        return
      }
      case WordPinStage.Unlocking: {
        const request: WordPinRequest = {
          operation: WordPinOperation.Unlock,
          pin,
          initializeSession,
        }
        await onSubmit(request)
        input.focus()
        return
      }
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Submitting:
      case WordPinStage.Closed:
        return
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
  {#if stage.kind === WordPinStage.Generating || stage.kind === WordPinStage.Submitting}
    <p role="status">{vault.t(vault.isVerifying
      ? I18N_KEYS.DeviceProtectionWordPinBusy
      : I18N_KEYS.CommonLoading)}</p>
  {:else if stage.kind === WordPinStage.Revealing}
    <p
      class="rounded-md border bg-muted p-4 text-lg leading-relaxed font-medium break-words"
      data-testid="device-protection-word-pin-words"
      translate="no"
      dir="ltr"
    >{stage.setup.words()}</p>
    <Button
      data-testid="device-protection-word-pin-continue"
      onclick={confirmWords}
    >{vault.t(I18N_KEYS.DeviceProtectionWordPinContinue)}</Button>
  {:else if stage.kind === WordPinStage.Confirming || stage.kind === WordPinStage.Unlocking}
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
