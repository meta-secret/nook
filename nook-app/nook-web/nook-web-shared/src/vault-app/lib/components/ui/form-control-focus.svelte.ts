import type { Attachment } from "svelte/attachments";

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

  readonly attach: Attachment<Control> = (element) => {
    const mounted: FocusTarget<Control> = {
      kind: ControlMount.Mounted,
      element,
    };
    this.target = mounted;
    return () => {
      // A replacement may already own focus when a previous branch tears down.
      switch (this.target) {
        case mounted:
          this.target = { kind: ControlMount.Detached };
      }
    };
  };

  focus(options?: FocusOptions): void {
    switch (this.target.kind) {
      case ControlMount.Detached:
        return;
      case ControlMount.Mounted:
        this.target.element.focus(options);
    }
  }
}
