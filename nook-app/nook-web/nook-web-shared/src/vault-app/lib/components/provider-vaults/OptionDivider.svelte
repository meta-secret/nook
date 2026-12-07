<!--
The quiet "or" between the identities a provider holds and the option to
create a new one.
-->
<script lang="ts">
  import { I18N_KEYS } from '../../../../generated/i18n-keys'
  import type { VaultState } from '$lib/vault.svelte'

  let { vault }: { vault: VaultState } = $props()
</script>

<div class="flex items-center justify-center py-1" aria-hidden="true">
  <span class="text-xs font-medium text-muted-foreground">
    {vault.t(I18N_KEYS.FirstRunOr)}
  </span>
</div>
