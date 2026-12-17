<script lang="ts">
  import { onMount } from 'svelte'
  import SetupDockBack from './login/SetupDockBack.svelte'
  import { focusHeadingOnEntry } from './login/focus-after-render'
  import type { NookWordPinSetup } from '$app-wasm'
  import {
    WordPinStage,
    WordPinFieldKind,
    type WordPinField,
    type WordPinFormState,
  } from './word-pin-state'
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

  let { vault, operation, initializeSession, onSubmit, onCancel, welcome = false }: {
    welcome?: boolean
    vault: VaultState
    operation: WordPinOperation
    initializeSession: boolean
    onSubmit: (request: WordPinRequest) => Promise<void>
    onCancel: () => void
  } = $props()

  const field = $props.id()
  let input: WordPinField = { kind: WordPinFieldKind.Detached }
  const enrolling = $derived(operation === WordPinOperation.Enroll)
  const submitButton = $derived.by(() => {
    switch (operation) {
      case WordPinOperation.Enroll:
        return { id: 'device-protection-word-pin-confirm', label: I18N_KEYS.DeviceProtectionWordPinConfirm }
      case WordPinOperation.Unlock:
        return { id: 'device-protection-word-pin-unlock', label: I18N_KEYS.DeviceProtectionWordPinUnlock }
    }
  })
  let stage = $state.raw<WordPinFormState>({ kind: WordPinStage.Generating })

  function clearInput(): void {
    switch (input.kind) {
      case WordPinFieldKind.Mounted:
        input.node.value = ''
        return
      case WordPinFieldKind.Detached:
        return
    }
  }

  function close(): void {
    clearInput()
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
    switch (document.visibilityState) {
      case 'visible':
        return
      case 'hidden':
        break
    }
    switch (stage.kind) {
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
        return cancel()
      case WordPinStage.Unlocking:
        return clearInput()
      case WordPinStage.Submitting:
      case WordPinStage.Closed:
        return
    }
  }

  function reveal(setup: NookWordPinSetup): void {
    switch (stage.kind) {
      case WordPinStage.Generating:
        stage = { kind: WordPinStage.Revealing, setup }
        return
      case WordPinStage.Closed:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
        setup.free()
    }
  }

  function generationFailed(): void {
    switch (stage.kind) {
      case WordPinStage.Generating:
        cancel()
        vault.errorMsg = vault.t(I18N_KEYS.DeviceProtectionWordPinSetupFailed)
        return
      case WordPinStage.Closed:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
        return
    }
  }

  async function generate(): Promise<void> {
    try {
      const result = await new DeviceProtectionActions(vault).beginWordPin()
      result.match(reveal, generationFailed)
    } catch {
      generationFailed()
    }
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
    switch (stage.kind) {
      case WordPinStage.Revealing:
        stage = { kind: WordPinStage.Confirming, setup: stage.setup }
        return
      case WordPinStage.Closed:
      case WordPinStage.Generating:
      case WordPinStage.Confirming:
      case WordPinStage.Submitting:
      case WordPinStage.Unlocking:
        return
    }
  }

  function finishEnrollment(): void {
    switch (stage.kind) {
      case WordPinStage.Submitting:
        return cancel()
      case WordPinStage.Closed:
      case WordPinStage.Generating:
      case WordPinStage.Revealing:
      case WordPinStage.Confirming:
      case WordPinStage.Unlocking:
        return
    }
  }

  function attachInput(node: HTMLInputElement) {
    const mounted: WordPinField = { kind: WordPinFieldKind.Mounted, node }
    input = mounted
    node.focus()
    return () => {
      node.value = ''
      switch (input) {
        case mounted:
          input = { kind: WordPinFieldKind.Detached }
      }
    }
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    switch (input.kind) {
      case WordPinFieldKind.Detached:
        return
      case WordPinFieldKind.Mounted:
        break
    }
    const node = input.node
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
        finishEnrollment()
        return
      }
      case WordPinStage.Unlocking: {
        const request: WordPinRequest = {
          operation: WordPinOperation.Unlock,
          pin,
          initializeSession,
        }
        await onSubmit(request)
        node.focus()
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

<div class="grid min-w-0 gap-4 text-start">
  {#if welcome && enrolling}
    <SetupDockBack
      label={vault.t(I18N_KEYS.CommonBack)}
      testId="device-protection-word-pin-cancel"
      disabled={vault.isVerifying}
      onBack={cancel}
    />
  {/if}
  <h2
    class={welcome ? 'setup-title' : 'text-xl font-semibold leading-tight'}
    {...welcome ? { tabindex: -1 } : {}}
    {@attach welcome ? focusHeadingOnEntry : () => {}}
  >
    {vault.t(I18N_KEYS.DeviceProtectionWordPinTitle)}
  </h2>
  {#if enrolling}
    <p class="text-sm text-muted-foreground">
      {vault.t(I18N_KEYS.DeviceProtectionWordPinDescription)}
    </p>
  {/if}
  {#if stage.kind === WordPinStage.Generating || stage.kind === WordPinStage.Submitting}
    <p role="status">
      {#if stage.kind === WordPinStage.Submitting}
        {vault.t(I18N_KEYS.DeviceProtectionWordPinBusy)}
      {:else}
        {vault.t(I18N_KEYS.CommonLoading)}
      {/if}
    </p>
  {:else if stage.kind === WordPinStage.Revealing}
    <p
      class="rounded-lg bg-[var(--recess)] p-4 text-lg leading-relaxed font-medium break-words"
      data-testid="device-protection-word-pin-words"
      translate="no"
      dir="ltr"
    >{stage.setup.words()}</p>
    <Button
      class="h-auto min-h-12 whitespace-normal py-2"
      data-testid="device-protection-word-pin-continue"
      onclick={confirmWords}
    >{vault.t(I18N_KEYS.DeviceProtectionWordPinContinue)}</Button>
  {:else if stage.kind === WordPinStage.Confirming || stage.kind === WordPinStage.Unlocking}
    <form class="grid gap-3" onsubmit={submit} autocomplete="off">
      <Label for={field}>{vault.t(I18N_KEYS.DeviceProtectionWordPinInput)}</Label>
      <Input
        id={field}
        class="min-h-12 text-base"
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
        class="h-auto min-h-12 whitespace-normal py-2"
        type="submit"
        disabled={vault.isVerifying}
        data-testid={submitButton.id}
      >
        {#if vault.isVerifying}
          {vault.t(I18N_KEYS.DeviceProtectionWordPinBusy)}
        {:else}
          {vault.t(submitButton.label)}
        {/if}
      </Button>
    </form>
  {/if}
  {#if enrolling && !welcome}
    <Button class="min-h-12" variant="ghost" disabled={vault.isVerifying} onclick={cancel}
      data-testid="device-protection-word-pin-cancel">
      {vault.t(I18N_KEYS.DeviceProtectionWordPinCancel)}
    </Button>
  {/if}
</div>
