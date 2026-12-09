// Published SPAs intercept even same-origin chooser links with pushState.
// Keep native link activation when an old build points at its private chooser.
const archiveScript = document.querySelector('script[data-nook-archive-tag]');
const paths = archiveScript?.getAttribute('data-nook-chooser-paths') || '';
const chooserLinks = new Map(
  paths.split(',').filter(Boolean).map((path) => [new URL('.' + path, import.meta.url).pathname, path]),
);

// Staging supplies the tag after checking this archive's release.json and source
// identity. The SPA recreates its header when the workspace changes.
const tag = archiveScript?.getAttribute('data-nook-archive-tag');
const app = document.getElementById('app');
if (app && tag) {
  const style = document.createElement('style');
  style.textContent = `
    @media (max-width: 639px) {
      header :has(> .nook-archive-version) { position: relative; }
      header :has(> .nook-archive-version) > [data-testid="nook-logo"] { margin-block-end: .75rem; }
      .nook-archive-version { position: absolute; inset-inline-start: 0; inset-block-start: calc(50% + .875rem); inline-size: 2.5rem; text-align: center; font-size: .625rem; line-height: 1.15; }
    }
  `;
  document.head.append(style);
  const version = document.createElement('span');
  const showVersion = () => {
    const wordmark = app.querySelector(
      'header [data-testid="nook-logo"] + span',
    );
    if (version.isConnected && version.previousElementSibling === wordmark) return;
    version.remove();
    if (wordmark?.textContent !== 'Nook') return;
    if (
      wordmark.closest('header')?.querySelector(
        '[data-testid="header-build-version"]',
      )
    )
      return;
    version.dataset.testid = 'header-build-version';
    version.className =
      'nook-archive-version text-xs font-medium text-muted-foreground';
    version.textContent = tag;
    wordmark.after(version);
  };
  showVersion();
  new MutationObserver(showVersion).observe(app, {
    childList: true,
    subtree: true,
  });
}

document.addEventListener(
  'click',
  (event) => {
    if (event.defaultPrevented || !(event.target instanceof Element)) return;
    const link = event.target.closest('a[href]');
    if (!(link instanceof HTMLAnchorElement) || link.origin !== location.origin)
      return;
    const destination = chooserLinks.get(link.pathname);
    if (!destination) return;
    link.pathname = destination;
    event.stopPropagation();
  },
  true,
);
