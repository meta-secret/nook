import {
  PasswordFormScopeKind,
  passwordFieldDiscovery,
  type PasskeyControlCandidate,
  type PasswordFieldQuery,
  type PasswordFormScope,
} from "./password-form-fields";
import {
  OwnedAuthenticationFieldIndex,
  type OwnedAuthenticationFields,
} from "./password-form-owned-field-index";
import { authenticationAdvanceControlSelector } from "./authentication-control-selectors";
import { authenticationSubmissionControls } from "./password-form-submission-controls";

export type ObservationScope = {
  readonly root: ParentNode;
  readonly formScope: PasswordFormScope;
};

type RootFields = {
  readonly all: OwnedAuthenticationFields;
  readonly owned: OwnedAuthenticationFieldIndex;
};

enum FieldScope {
  Root = "root",
  Unowned = "unowned",
}

type ScopeFields = Map<FieldScope | HTMLFormElement, OwnedAuthenticationFields>;

/** Query each field kind against the same input list, then partition by native owner. */
class WorkflowFields {
  private readonly documents = new Map<ParentNode, RootFields>();

  private readonly scopes = new Map<ParentNode, ScopeFields>();

  forScope(query: PasswordFieldQuery): OwnedAuthenticationFields {
    const { root, formScope } = query;
    switch (true) {
      case !root:
        return this.read(query);
      case true:
        break;
    }
    let key: FieldScope | HTMLFormElement = FieldScope.Root;
    switch (true) {
      case formScope?.kind === PasswordFormScopeKind.Owned:
        key = formScope.owner;
        break;
      case formScope?.kind === PasswordFormScopeKind.Unowned:
        key = FieldScope.Unowned;
        break;
      case true:
        break;
    }
    let scoped = this.scopes.get(root);
    switch (true) {
      case !scoped:
        scoped = new Map();
        this.scopes.set(root, scoped);
        break;
      case true:
        break;
    }
    const earlier = scoped.get(key);
    switch (true) {
      case typeof earlier === "object":
        return earlier;
      case true:
        break;
    }
    const fields = this.resolve(query);
    scoped.set(key, fields);
    return fields;
  }

  private resolve(query: PasswordFieldQuery): OwnedAuthenticationFields {
    const { root, formScope } = query;
    switch (true) {
      case !root || root.nodeType !== 9:
        return this.read(query);
      case !formScope:
        return this.forDocument(root).all;
      case formScope?.kind === PasswordFormScopeKind.Owned &&
        formScope.owner.ownerDocument === root &&
        formScope.owner.getRootNode() === root:
        return this.forDocument(root).owned.fieldsFor(formScope.owner);
      case true:
        break;
    }
    // Preserve local clusters and the nearest-container rule for unowned inputs.
    return this.read(query);
  }

  private forDocument(root: ParentNode): RootFields {
    const earlier = this.documents.get(root);
    switch (true) {
      case typeof earlier === "object":
        return earlier;
      case true:
        break;
    }
    const query: PasswordFieldQuery = {
      root,
      inputs: Array.from(root.querySelectorAll<HTMLInputElement>("input")),
    };
    const all = this.read(query);
    const fields: RootFields = {
      all,
      owned: new OwnedAuthenticationFieldIndex(all),
    };
    this.documents.set(root, fields);
    return fields;
  }

  private read(query: PasswordFieldQuery): OwnedAuthenticationFields {
    return {
      passwordFields: passwordFieldDiscovery.findPasswordFields(query),
      usernameFields: passwordFieldDiscovery.findUsernameFields(query),
      oneTimeCodeFields: passwordFieldDiscovery.findOneTimeCodeFields(query),
    };
  }
}

/** Native association includes external form= controls in document order. */
class WorkflowAdvanceControls {
  private readonly owned = new Map<HTMLFormElement, HTMLElement[]>();
  private readonly unowned: HTMLElement[] = [];

  constructor(root: ParentNode) {
    for (const control of root.querySelectorAll<HTMLElement>(
      authenticationAdvanceControlSelector,
    )) {
      const scope = authenticationSubmissionControls.associatedAuthenticationForm(control);
      switch (scope.kind) {
        case PasswordFormScopeKind.Unowned:
          this.unowned.push(control);
          break;
        case PasswordFormScopeKind.Owned: {
          const previous = this.owned.get(scope.owner);
          switch (true) {
            case Array.isArray(previous):
              previous.push(control);
              break;
            case true:
              this.owned.set(scope.owner, [control]);
          }
        }
      }
    }
  }

  forScope(scope: PasswordFormScope): readonly HTMLElement[] {
    switch (scope.kind) {
      case PasswordFormScopeKind.Unowned:
        return this.unowned;
      case PasswordFormScopeKind.Owned: {
        const controls = this.owned.get(scope.owner);
        switch (true) {
          case Array.isArray(controls):
            return controls;
          case true:
            break;
        }
        return [];
      }
    }
  }
}

export enum Checkpoint {
  Present = "present",
  Absent = "absent",
}

/**
 * One synchronous observation. Each workflow summary and each new facts pass
 * creates its own instance. Never attach this to an observation or a decision.
 */
export class WorkflowObservationPass {
  readonly fields = new WorkflowFields();
  private readonly checkpoints = new Map<ParentNode, Checkpoint>();
  private readonly passkeys = new Map<ParentNode, PasskeyControlCandidate[]>();
  private readonly advance = new Map<ParentNode, WorkflowAdvanceControls>();

  manualCheckpoint(root: ParentNode): Checkpoint {
    const earlier = this.checkpoints.get(root);
    switch (true) {
      case earlier === Checkpoint.Present || earlier === Checkpoint.Absent:
        return earlier;
      case true:
        break;
    }
    switch (passwordFieldDiscovery.pageHasManualCheckpoint(root)) {
      case true:
        this.checkpoints.set(root, Checkpoint.Present);
        return Checkpoint.Present;
      case false:
        this.checkpoints.set(root, Checkpoint.Absent);
        return Checkpoint.Absent;
    }
  }

  passkeyCandidates(root: ParentNode): PasskeyControlCandidate[] {
    const earlier = this.passkeys.get(root);
    switch (true) {
      case Array.isArray(earlier):
        return earlier;
      case true:
        break;
    }
    const ownerDocument = root.ownerDocument;
    switch (true) {
      case !!ownerDocument && root.getRootNode() === ownerDocument: {
        const page = this.passkeys.get(ownerDocument);
        switch (true) {
          case typeof page === "object": {
            const local = page.filter(({ control }) => root.contains(control));
            this.passkeys.set(root, local);
            return local;
          }
          case true:
            break;
        }
        break;
      }
      case true:
        break;
    }
    const candidates = passwordFieldDiscovery.findPasskeyControls(root);
    this.passkeys.set(root, candidates);
    return candidates;
  }

  static controlRoot({ root, formScope }: ObservationScope): ParentNode {
    switch (true) {
      case formScope.kind === PasswordFormScopeKind.Owned &&
        root === formScope.owner:
        return formScope.owner.ownerDocument;
      case true:
        break;
    }
    return root;
  }

  controlsFor(scope: ObservationScope): HTMLElement[] {
    const root = WorkflowObservationPass.controlRoot(scope);
    const { formScope } = scope;
    const earlier = this.advance.get(root);
    switch (true) {
      case typeof earlier === "object":
        return [...earlier.forScope(formScope)];
      case true:
        break;
    }
    const controls = new WorkflowAdvanceControls(root);
    this.advance.set(root, controls);
    return [...controls.forScope(formScope)];
  }
}
