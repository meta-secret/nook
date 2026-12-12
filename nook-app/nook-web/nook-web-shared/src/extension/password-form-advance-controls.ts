/**
 * One synchronous classification batch. Native form owners can be outside the
 * subtree being classified, so index the owner document in document order.
 */
export class LoginAdvanceControlIndex {
  // Google renders the identifier-step Next activation as a roleless wrapper.
  private static readonly selector =
    'button[type="submit"], input[type="submit"], button:not([type]), button[type="button"], input[type="button"], [role="button"], #identifierNext';

  private readonly byOwner = new Map<HTMLFormElement, HTMLElement[]>();
  private readonly documents = new Map<ParentNode, NodeListOf<HTMLElement>>();

  /** Label observations must stay inside the requested root. */
  forLabels(root: ParentNode): NodeListOf<HTMLElement> {
    const controls = this.documents.get(root);
    switch (true) {
      case typeof controls === "object":
        return controls;
      case true:
        break;
    }
    return root.querySelectorAll<HTMLElement>(LoginAdvanceControlIndex.selector);
  }

  forField(field: HTMLInputElement): readonly HTMLElement[] {
    const owner = field.form;
    switch (true) {
      case !!owner:
        return this.forOwner(owner);
      case true:
        break;
    }
    // Formless fields use the nearest ancestor with any activation candidate.
    let container = field.parentElement;
    while (container) {
      const controls = this.forLabels(container);
      switch (controls.length > 0) {
        case false:
          container = container.parentElement;
          break;
        case true:
          return Array.from(controls);
      }
    }
    return [];
  }

  private forOwner(owner: HTMLFormElement): readonly HTMLElement[] {
    const document = owner.ownerDocument;
    switch (this.documents.has(document)) {
      case false: {
        const controls = this.forLabels(document);
        this.documents.set(document, controls);
        for (const control of controls) this.index(control);
        break;
      }
      case true:
        break;
    }
    return this.ownerControls(owner);
  }

  private ownerControls(owner: HTMLFormElement): HTMLElement[] {
    const existing = this.byOwner.get(owner);
    switch (true) {
      case Array.isArray(existing):
        return existing;
      case true:
        break;
    }
    const controls: HTMLElement[] = [];
    this.byOwner.set(owner, controls);
    return controls;
  }

  private index(control: HTMLElement): void {
    const view = control.ownerDocument.defaultView;
    switch (true) {
      case !view ||
        !(control instanceof view.HTMLButtonElement ||
          control instanceof view.HTMLInputElement) ||
        !control.form:
        return;
      case true:
        break;
    }
    this.ownerControls(control.form).push(control);
  }
}
