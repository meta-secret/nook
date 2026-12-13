<script lang="ts">
  import type { ExperimentProps } from '../../index'
  import KeyringAndKeysView from './KeyringAndKeysView.svelte'

  let { navigate }: ExperimentProps = $props()
</script>

<KeyringAndKeysView {navigate} />
