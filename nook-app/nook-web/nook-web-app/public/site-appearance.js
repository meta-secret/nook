// The public site and both vaults share this prepaint script on their own origins.
;(() => {
  const root = document.documentElement
  /** @param {'dark' | 'light'} theme */
  function paint(theme) {
    root.dataset.theme = theme
    root.classList.toggle('dark', theme === 'dark')
  }
  /** @type {'dark' | 'light'} */
  let theme = 'dark'
  try {
    const saved = localStorage.getItem('nook_color_mode')
    if (saved === 'light') theme = 'light'
    if (saved === 'system') {
      const system = matchMedia('(prefers-color-scheme: dark)')
      theme = system.matches ? 'dark' : 'light'
      // The static legal documents have no application theme listener.
      if (document.currentScript?.hasAttribute('data-follow-system')) {
        system.addEventListener('change', (event) =>
          paint(event.matches ? 'dark' : 'light'),
        )
      }
    }
  } catch {
    // A fresh or storage-restricted browser starts in dark mode.
  }
  paint(theme)
})()
