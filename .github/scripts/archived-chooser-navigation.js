// Published SPAs intercept even same-origin chooser links with pushState.
// Keep native link activation when an old build points at its private chooser.
const mountedChooser = new URL('releases/', import.meta.url).pathname;

// Staging supplies the tag after checking this archive's release.json and source
// identity. The SPA recreates its header when the workspace changes.
const tag = document.querySelector('script[data-nook-archive-tag]')?.dataset
  .nookArchiveTag;
const app = document.getElementById('app');
if (app && tag) {
  const style = document.createElement('style');
  style.textContent = `
    .nook-archive-brand { display: contents; }
    @media (max-width: 639px) {
      .nook-archive-brand { display: inline-flex; flex: none; flex-direction: column; align-items: center; max-inline-size: 2.5rem; }
      .nook-archive-brand > [data-testid="header-build-version"] { max-inline-size: 100%; overflow-wrap: anywhere; font-size: .625rem; line-height: 1.15; }
    }
  `;
  document.head.append(style);
  let version;
  const showVersion = () => {
    if (version?.isConnected) return;
    const wordmark = app.querySelector(
      'header [data-testid="nook-logo"] + span',
    );
    if (wordmark?.textContent !== 'Nook') return;
    version = wordmark.parentElement?.querySelector(
      '[data-testid="header-build-version"]',
    );
    if (version) return;
    version = document.createElement('span');
    version.dataset.testid = 'header-build-version';
    version.className = 'text-xs font-medium text-muted-foreground';
    version.textContent = tag;
    const brand = document.createElement('span');
    brand.className = 'nook-archive-brand';
    const logo = wordmark.previousElementSibling;
    logo.before(brand);
    brand.append(logo, wordmark, version);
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
    if (link.pathname === mountedChooser) link.pathname = '/releases/';
    else if (link.pathname === mountedChooser + 'ru')
      link.pathname = '/releases/ru';
    else return;
    event.stopPropagation();
  },
  true,
);
