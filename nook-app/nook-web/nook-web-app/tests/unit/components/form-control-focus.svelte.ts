enum ControlMount {
  Detached,
  Mounted,
}

type FocusTarget<Control extends HTMLElement> =
  | { readonly kind: ControlMount.Detached }
  | { readonly kind: ControlMount.Mounted; readonly element: Control }

/** Receive Svelte's native ref lifecycle and fail a focus request made outside it. */
export class FormControlFocus<Control extends HTMLElement> {
  private target = $state.raw<FocusTarget<Control>>({
    kind: ControlMount.Detached,
  })

  get ref(): ReturnType<typeof $state<Control>> {
    switch (this.target.kind) {
      case ControlMount.Detached:
        return
      case ControlMount.Mounted:
        return this.target.element
    }
  }

  set ref(element: ReturnType<typeof $state<Control>>) {
    // Svelte clears a bound ref at teardown, so decode the browser value here.
    switch (true) {
      case element instanceof HTMLElement:
        this.target = { kind: ControlMount.Mounted, element }
        return
      case true:
        this.target = { kind: ControlMount.Detached }
    }
  }

  focus(): void {
    switch (this.target.kind) {
      case ControlMount.Detached:
        throw new Error('Cannot focus a detached form control')
      case ControlMount.Mounted:
        this.target.element.focus()
    }
  }
}
