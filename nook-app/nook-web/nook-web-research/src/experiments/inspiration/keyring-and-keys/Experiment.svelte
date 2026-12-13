<script lang="ts">
  import type { ExperimentProps } from '../../index'
  import KeyringAndKeysView from '../../keyring-management/keyring-keys/KeyringAndKeysView.svelte'

  let { navigate }: ExperimentProps = $props()
</script>

<KeyringAndKeysView {navigate} />
