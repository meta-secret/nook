<script lang="ts">
  import { Button } from '$lib/components/ui/button'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Input, InputOwnership } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { Textarea } from '$lib/components/ui/textarea'
  import { FormControlFocus } from '$lib/components/ui/form-control-focus.svelte'

  let title = $state('start')
  let notes = $state('')
  let enabled = $state(false)
  let changes = $state(0)
  const titleField = new FormControlFocus<HTMLInputElement>()
  const action = new FormControlFocus<HTMLButtonElement>()
  let show = $state(false)
</script>

<form aria-label="controls">
  <Label for="title">Title</Label>
  <Input
    id="title"
    name="title"
    required
    class="h-11"
    {@attach titleField.attach}
    bind:value={title}
  />
  <Textarea name="notes" aria-label="Notes" rows={3} bind:value={notes} />
  <Label variant="plain">
    <Checkbox
      name="enabled"
      value="yes"
      bind:checked={enabled}
      onchange={() => changes++}
    />
    Enabled
  </Label>
  <output>{title}/{notes}/{enabled}/{changes}</output>
  <Input
    ownership={InputOwnership.DOM}
    type="password"
    aria-label="Secret"
    autocomplete="new-password"
    disabled={enabled}
    oninput={() => action.focus()}
  />
  <Input type="file" multiple aria-label="Files" />
  <Button
    variant="plain"
    class="custom"
    {@attach action.attach}
    onclick={() => titleField.focus()}>Focus</Button
  >
  <Button
    variant="icon-action"
    onclick={() => (show = !show)}
    aria-pressed={show}>Toggle</Button
  >
  <Button type="submit">Submit</Button>
</form>
