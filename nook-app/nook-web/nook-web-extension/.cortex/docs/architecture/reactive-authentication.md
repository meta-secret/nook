# Reactive authentication in the browser extension

The [Nook design principle](../../../../../../AGENTS.md#reactive-design)
sets the target for the extension migration.

> Nook is reactive by default. Every recurring operation must have an explicit owner, activation condition, bounded scope and termination condition. Ordinary browsing must incur no recurring authentication work without relevant evidence or user intent.

## Activation and scope

- Keep discovery responsive to newly inserted forms and focused fields.
  Unrelated page updates must not trigger repeated authentication scans
  or runtime requests.
- Limit each response to the affected field, form or active workflow.
  Pass bounded observations to the [Pilot classifier](../spec/browser-extension.md#nook-pilot-authentication-control-plane).
  Rust/WASM retains classification and approval decisions.
- The component that starts recurring work must stop it when its evidence
  expires, its target becomes invalid or its workflow ends.

## A pending save

After a captured submission, `PendingSaveEvidenceMonitor` may watch for
[outcome evidence](../spec/browser-extension.md#classify-fresh-outcome-evidence)
for that submission alone. Stop the watch when the decision ends the wait,
the deadline passes or the offer is discarded. Keep the monitor off when
there is no pending submission.
