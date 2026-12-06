export const authenticationFactAttributeFilter = [
  "action",
  "alt",
  "aria-disabled",
  "aria-hidden",
  "aria-label",
  "aria-labelledby",
  "autocomplete",
  "class",
  "data-nook-manual-checkpoint",
  "data-nook-passkey-control",
  "data-qa",
  "data-testid",
  "disabled",
  "for",
  "form",
  "formaction",
  "formmethod",
  "hidden",
  "href",
  "id",
  "inert",
  "method",
  "name",
  "onchange",
  "oninput",
  "open",
  "placeholder",
  "readonly",
  "role",
  "src",
  "style",
  "title",
  "type",
  "value",
] as const;

export const authenticationFactObserverOptions = {
  attributes: true,
  attributeOldValue: true,
  attributeFilter: [...authenticationFactAttributeFilter],
  childList: true,
  characterData: true,
  subtree: true,
} as const satisfies MutationObserverInit;

export const AUTHENTICATION_FACT_SCAN_DEBOUNCE_MS = 150;

const authenticationFactCharacterDataScopeSelector =
  'a, button, form, h1, h2, h3, h4, h5, h6, input, label, legend, p, select, textarea, [role="button"], [role="form"], [role="heading"], [aria-label], [title], [data-nook-passkey-control]';

const authenticationFactLabelledControlSelector =
  'a[href][aria-labelledby], button[aria-labelledby], input[type="button"][aria-labelledby], input[type="image"][aria-labelledby], input[type="submit"][aria-labelledby], [role="button"][aria-labelledby], [data-nook-passkey-control][aria-labelledby]';

const authenticationFactElementSelector =
  'a, button, form, h1, h2, h3, h4, h5, h6, iframe, input, label, legend, p, select, textarea, [role="button"], [role="form"], [role="heading"], [data-nook-manual-checkpoint], [data-nook-passkey-control]';

const authenticationFactNestedScopeSelector =
  'a, button, input, label, legend, select, textarea, [role="button"], [data-nook-passkey-control]';

export type AuthenticationMutationBatch = readonly MutationRecord[];

export type AuthenticationFactMutation = {
  type: MutationRecord["type"];
  target: Node;
  attributeName?: MutationRecord["attributeName"];
  oldValue?: MutationRecord["oldValue"];
};

type LabelledAuthenticationControlDependency = {
  element: Element;
  previousId: string | false;
  batch?: AuthenticationLabelBatch;
};

type AuthenticationLabelBatch = {
  referencedIdsByDocument: Map<Document, Set<string>>;
  inspected: Set<Element>;
};

export const AUTHENTICATION_SUBMIT_VALUE_SOURCE =
  "nook-authentication-submit-value-v1";

export type AuthenticationSourceMessage = { source?: string };
type InputValueGetter = () => string;
type InputValueSetter = (value: string) => void;

enum InputValueAccessorKind {
  Unavailable = "unavailable",
  Available = "available",
}

type InputValueGetterDecode =
  | { readonly kind: InputValueAccessorKind.Unavailable }
  | {
      readonly kind: InputValueAccessorKind.Available;
      readonly getter: InputValueGetter;
    };

type InputValueSetterDecode =
  | { readonly kind: InputValueAccessorKind.Unavailable }
  | {
      readonly kind: InputValueAccessorKind.Available;
      readonly setter: InputValueSetter;
    };

/** Owns this browser host’s resources and interaction lifecycle. */
class AuthenticationFactObserver {
  constructor(private readonly browser: typeof globalThis) {}

  private decodeInputValueGetter(
    value: PropertyDescriptor["get"],
  ): InputValueGetterDecode {
    return typeof value === "function"
      ? { kind: InputValueAccessorKind.Available, getter: value }
      : { kind: InputValueAccessorKind.Unavailable };
  }

  private decodeInputValueSetter(
    value: PropertyDescriptor["set"],
  ): InputValueSetterDecode {
    return typeof value === "function"
      ? { kind: InputValueAccessorKind.Available, setter: value }
      : { kind: InputValueAccessorKind.Unavailable };
  }

  private elementLabelsAuthenticationControl({
    element,
    previousId,
    batch,
  }: LabelledAuthenticationControlDependency): boolean {
    const document = element.ownerDocument;
    let referencedIds = batch?.referencedIdsByDocument.get(document);
    if (!referencedIds) {
      referencedIds = this.labelledAuthenticationControlIds(document);
      batch?.referencedIdsByDocument.set(document, referencedIds);
    }
    if (referencedIds.size === 0) return false;
    // The subtree is stable during this delivery, but each record can carry
    // a different previous ID, including one no longer present in the DOM.
    if (previousId && referencedIds.has(previousId)) return true;
    if (batch?.inspected.has(element)) return false;
    batch?.inspected.add(element);
    let labelElement: Element | false = element;
    while (labelElement) {
      if (labelElement.id && referencedIds.has(labelElement.id)) return true;
      labelElement = ((v) => (v ? v : false))(labelElement.parentElement);
    }
    for (const descendant of element.querySelectorAll("[id]")) {
      if (referencedIds.has(descendant.id)) return true;
    }
    return false;
  }

  private labelledAuthenticationControlIds(document: Document): Set<string> {
    const ids = new Set<string>();
    for (const control of document.querySelectorAll(
      authenticationFactLabelledControlSelector,
    )) {
      const labelledBy = control.getAttribute("aria-labelledby");
      switch (true) {
        case typeof labelledBy === "string":
          for (const id of labelledBy.split(/\s+/u)) ids.add(id);
          break;
        case true:
        default:
          break;
      }
    }
    return ids;
  }

  authenticationFactMutationsTouchLabelDependency(
    mutations: AuthenticationMutationBatch,
  ): boolean {
    const batch: AuthenticationLabelBatch = {
      referencedIdsByDocument: new Map(),
      inspected: new Set(),
    };
    return mutations.some((mutation) => {
      const previousId =
        mutation.type === "attributes" &&
        mutation.attributeName === "id" &&
        mutation.oldValue
          ? mutation.oldValue
          : false;
      const touchesLabel = (node: Node): boolean => {
        // A parent search includes the target itself. Detached subtrees
        // must still be searched when their former labels are removed.
        const element =
          node.parentElement || (node instanceof Element ? node : false);
        if (!element) return false;
        const dependency: LabelledAuthenticationControlDependency = {
          element,
          previousId,
          batch,
        };
        return this.elementLabelsAuthenticationControl(dependency);
      };
      if (touchesLabel(mutation.target)) return true;
      if (mutation.type !== "childList") return false;
      for (const node of mutation.addedNodes)
        if (touchesLabel(node)) return true;
      for (const node of mutation.removedNodes)
        if (touchesLabel(node)) return true;
      return false;
    });
  }

  private attributeTargetCanAffectAuthenticationFacts(
    mutation: AuthenticationFactMutation,
  ): boolean {
    const element =
      mutation.target instanceof Element ? mutation.target : false;
    if (!element) return false;
    if (
      mutation.attributeName === "data-nook-manual-checkpoint" ||
      mutation.attributeName === "data-nook-passkey-control" ||
      (mutation.attributeName === "role" &&
        (mutation.oldValue === "button" || mutation.oldValue === "form"))
    ) {
      return true;
    }
    if (
      element.matches(authenticationFactElementSelector) ||
      element.closest(authenticationFactNestedScopeSelector) ||
      element.querySelector(authenticationFactElementSelector)
    ) {
      return true;
    }
    const previousId =
      mutation.attributeName === "id" && mutation.oldValue
        ? mutation.oldValue
        : false;
    const dependency: LabelledAuthenticationControlDependency = {
      element,
      previousId,
    };
    return this.elementLabelsAuthenticationControl(dependency);
  }

  authenticationFactMutationRequiresScan(
    mutation: AuthenticationFactMutation,
  ): boolean {
    if (mutation.type === "attributes") {
      return this.attributeTargetCanAffectAuthenticationFacts(mutation);
    }
    if (mutation.type !== "characterData") return true;
    const node = mutation.target;
    const element =
      node instanceof Text
        ? node.parentElement
        : node instanceof Element
          ? node
          : false;
    if (!element) return false;
    const dependency: LabelledAuthenticationControlDependency = {
      element,
      previousId: false,
    };
    return Boolean(
      element.closest(authenticationFactCharacterDataScopeSelector) ||
      this.elementLabelsAuthenticationControl(dependency),
    );
  }

  notifyAuthenticationSubmitValueAssigned(): void {
    const targetOrigin = this.browser.location.origin;
    if (targetOrigin === "null") return;
    const message: Parameters<typeof this.browser.window.postMessage>[0] = {
      source: AUTHENTICATION_SUBMIT_VALUE_SOURCE,
    };
    this.browser.window.postMessage(message, targetOrigin);
  }

  isAuthenticationSubmitValueMessage(
    event: MessageEvent<AuthenticationSourceMessage>,
  ): boolean {
    if (
      this.browser.location.origin === "null" ||
      event.origin === "null" ||
      event.origin !== this.browser.location.origin ||
      event.source !== this.browser.window
    ) {
      return false;
    }
    const data = event.data;
    if (!data || typeof data !== "object") return false;
    return (
      "source" in data && data.source === AUTHENTICATION_SUBMIT_VALUE_SOURCE
    );
  }

  observeAuthenticationSubmitValueAssignments(
    onChange: () => void,
  ): () => void {
    const descriptor = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    );
    if (!descriptor || !descriptor.get || !descriptor.set) {
      return () => {};
    }
    const getter = this.decodeInputValueGetter(descriptor.get);
    if (getter.kind === InputValueAccessorKind.Unavailable) return () => {};
    const setter = this.decodeInputValueSetter(descriptor.set);
    if (setter.kind === InputValueAccessorKind.Unavailable) return () => {};
    const originalGet = getter.getter;
    const originalSet = setter.setter;
    const valueProperty: PropertyDescriptor & ThisType<HTMLInputElement> = {
      configurable: true,
      get(): string {
        return originalGet.call(this);
      },
      set(next: string): void {
        const previous = originalGet.call(this);
        originalSet.call(this, next);
        if (
          previous !== next &&
          (this.type === "submit" ||
            this.type === "image" ||
            this.type === "button")
        ) {
          onChange();
        }
      },
    };
    if (typeof descriptor.enumerable === "boolean")
      valueProperty.enumerable = descriptor.enumerable;
    Object.defineProperty(HTMLInputElement.prototype, "value", valueProperty);
    return () => {
      Object.defineProperty(HTMLInputElement.prototype, "value", descriptor);
    };
  }
}

export const authenticationFactObserver = new AuthenticationFactObserver(
  globalThis,
);
