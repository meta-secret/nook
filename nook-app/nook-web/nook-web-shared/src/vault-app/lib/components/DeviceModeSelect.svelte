<script lang="ts">
  import { Label } from '$lib/components/ui/label'
  import { I18N_KEYS } from '../../../generated/i18n-keys'
  import { DeviceMode } from '$app-wasm'
  import * as Select from '$lib/components/ui/select'
  import type { VaultState } from '$lib/vault.svelte'

  let {
    vault,
    id,
    disabled = false,
    onboarding = false,
  }: {
    vault: VaultState
    id: string
    disabled?: boolean
    onboarding?: boolean
  } = $props()

  const modes = [
    {
      value: DeviceMode.Standard,
      title: I18N_KEYS.DeviceProtectionModeStandardTitle,
      description: I18N_KEYS.DeviceProtectionModeStandardDescription,
    },
    {
      value: DeviceMode.AntiHacker,
      title: I18N_KEYS.DeviceProtectionModeAntiHackerTitle,
      description: I18N_KEYS.DeviceProtectionModeAntiHackerDescription,
    },
  ] as const
  const selected = $derived(
    modes.find((mode) => mode.value === vault.draftDeviceMode) || modes[0],
  )

  function selectMode(value: string): void {
    const option = modes.find((mode) => String(mode.value) === value)
    if (option) vault.draftDeviceMode = option.value
  }
</script>

{#if onboarding}
  <fieldset class="grid gap-2" {disabled} data-testid="mode-group-device">
    <legend class="text-sm font-medium"
      >{vault.t(I18N_KEYS.DeviceProtectionModeGroupLabel)}</legend
    >
    {#each modes as mode (mode.value)}
      <Label variant="plain" class="flex min-h-11 cursor-pointer items-start gap-2 text-sm">
        <input
          type="radio"
          class="mt-1"
          name={id}
          value={mode.value}
          checked={vault.draftDeviceMode === mode.value}
          onchange={() => (vault.draftDeviceMode = mode.value)}
        />
        <span
          ><strong class="font-medium">{vault.t(mode.title)}</strong><span
            class="block text-xs text-muted-foreground"
            >{vault.t(mode.description)}</span
          ></span
        >
      </Label>
    {/each}
  </fieldset>
{:else}
  <div class="space-y-2" data-testid="mode-group-device">
    <Label variant="block" class="text-foreground" for={id}
      >{vault.t(I18N_KEYS.DeviceProtectionModeGroupLabel)}</Label
    >
    <Select.Root
      type="single"
      value={String(vault.draftDeviceMode)}
      onValueChange={selectMode}
      {disabled}
    >
      <Select.Trigger
        {id}
        class="h-10 w-full bg-background px-3"
        data-testid="device-mode-select"
        aria-describedby={`${id}-description`}
        >{vault.t(selected.title)}</Select.Trigger
      >
      <Select.Content portalProps={{ disabled: true }}>
        {#each modes as mode (mode.value)}
          <Select.Item value={String(mode.value)}
            >{vault.t(mode.title)}</Select.Item
          >
        {/each}
      </Select.Content>
    </Select.Root>
    <p
      id={`${id}-description`}
      class="text-xs text-pretty text-muted-foreground"
    >
      {vault.t(selected.description)}
    </p>
  </div>
{/if}
