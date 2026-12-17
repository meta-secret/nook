<script lang="ts">
  import { I18N_KEYS } from "../../../../generated/i18n-keys";
  import type { VaultState } from "$lib/vault.svelte";
  import SetupDockBack from "./SetupDockBack.svelte";

  let {
    vault,
    testId,
    disabled = false,
    onBack,
  }: {
    vault: VaultState;
    testId: string;
    disabled?: boolean;
    onBack: () => void;
  } = $props();
</script>

<SetupDockBack
  label={vault.t(I18N_KEYS.CommonBack)}
  {testId}
  {disabled}
  {onBack}
/>
