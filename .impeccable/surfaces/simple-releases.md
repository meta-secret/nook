---
primaryTarget: nook-app/nook-web/nook-web-shared/src/vault-app/lib/components/app/SimpleReleasesPage.svelte
---

## Direction contract

People open Releases to identify the build they are running and choose a published version. The selector sits beside Nook’s header identity on desktop and phone, including before setup or unlock.

The shared header frame, shield, blue-gray canvas, outlined controls and square list rows belong to the existing app. A narrow content column accommodates one version, its source, and an explicit open action per row.

The first viewport pairs the Back control and Releases heading, identifies the running build, then starts the available versions list. Use a monospaced abbreviation only for source commits; full source identity remains accessible.

Use the verified deployment channel and release identity. Preview, development, unidentified builds, empty inventory and unavailable inventory each have their own presentation.

Back restores the prior workspace on in-app navigation. The direct public route uses the same chooser before vault initialization. Check keyboard navigation, desktop and phone layouts, both locales, and real archived bytes before handoff.
