enum ControlMount {
  Detached,
  Mounted,
}

type FocusTarget<Control extends HTMLElement> =
  | { readonly kind: ControlMount.Detached }
  | { readonly kind: ControlMount.Mounted; readonly element: Control };

/** Focus a mounted control, including after a tick that may have closed its panel. */
export class FormControlFocus<Control extends HTMLElement> {
  private target = $state.raw<FocusTarget<Control>>({
    kind: ControlMount.Detached,
  });

  get ref(): ReturnType<typeof $state<Control>> {
    switch (this.target.kind) {
      case ControlMount.Detached:
        return;
      case ControlMount.Mounted:
        return this.target.element;
    }
  }

  set ref(element: ReturnType<typeof $state<Control>>) {
    // Svelte clears a bound ref at teardown, so decode the browser value here.
    switch (true) {
      case element instanceof HTMLElement:
        this.target = { kind: ControlMount.Mounted, element };
        return;
      case true:
        this.target = { kind: ControlMount.Detached };
    }
  }

  containsFocusInParent(): boolean {
    switch (this.target.kind) {
      case ControlMount.Detached:
        return false;
      case ControlMount.Mounted: {
        const element = this.target.element;
        return Boolean(
          element.parentElement?.contains(element.ownerDocument.activeElement),
        );
      }
    }
  }

  focus(): void {
    switch (this.target.kind) {
      case ControlMount.Detached:
        return;
      case ControlMount.Mounted:
        this.target.element.focus();
    }
  }
}
