export const landingMessages = {
  en: {
    'meta.title': 'Nook — Keys, not accounts',
    'meta.description':
      'Nook is an open-source, client-side password and secrets manager for encrypted vaults that stay under your control.',
    'language.label': 'Page language',
    'theme.switch_dark': 'Switch to dark mode',
    'theme.switch_light': 'Switch to light mode',
    'nav.menu': 'Navigation menu',
    'nav.skip': 'Skip to content',
    'hero.simple_hint': 'Everyday passwords',
    'hero.sentinel_hint': 'Quorum-protected secrets',
    'diagram.label': 'Explore vault access',
    'preview.example': 'Preview',
    'preview.personal': 'Personal vault',
    'preview.items': 'Vault items',
    'preview.work_email': 'Work email',
    'preview.login': 'Login',
    'preview.project_api': 'Project API',
    'preview.api_key': 'API key',
    'preview.travel': 'Travel details',
    'preview.secure_note': 'Secure note',
    'preview.locations': 'Storage locations',
    'preview.this_browser': 'This browser',
    'preview.local_copy': 'Encrypted on this device',
    'preview.local': 'Local',
    'preview.personal_sync': 'Personal cloud sync',
    'preview.optional': 'Optional',
    'preview.folder': 'Local folder',
    'preview.folder_copy': 'Encrypted folder copy',
    'preview.access': 'Device access',
    'preview.device_key': 'Device key enrolled',
    'preview.approved': 'Approved',
    'preview.laptop': 'New laptop',
    'preview.request': 'Waiting for your approval',
    'preview.pending': 'Pending',
    'preview.pairing': 'Pairs with Simple Vault',
    'preview.unpaired': 'Unpaired',
    'preview.match': 'Matching login',
    'preview.approval': 'Approval required to fill',
    'diagram.browser': 'Your browser',
    'diagram.storage': 'Your storage',
    'diagram.devices': 'Approved devices',
    'diagram.browser_detail':
      'A passkey or local PIN protects this browser’s device identity. An authorized identity unlocks the vault on this device.',
    'diagram.storage_detail':
      'Sync is optional. Your storage provider carries encrypted copies and cannot grant a device access to the vault.',
    'diagram.devices_detail':
      'Approve each additional device before it can open your vault. The browser extension pairs separately with Simple Vault.',
    'architecture.identity': 'Device identity',
    'architecture.keys': 'Sealed root keys',
    'architecture.sync': 'Encrypted sync',
    'architecture.log': 'Event history',
    'inventory.eyebrow': 'Cryptography',
    'inventory.status': 'Implementation',
    'nav.label': 'Public pages',
    'nav.open_app': 'Open app',
    'nav.open_nook': 'Open Nook',
    'nav.open_simple': 'Simple Vault',
    'nav.open_sentinel': 'Sentinel Vault',
    'nav.architecture': 'Architecture',
    'nav.cryptography': 'Cryptography',
    'nav.privacy': 'Privacy',
    'nav.terms': 'Terms',
    'nav.source': 'Source',
    'github.short': 'GitHub',
    'github.link_label': 'View Nook on GitHub',
    'github.stars_label': 'GitHub stars',
    'hero.eyebrow': 'Local-first password manager',
    'hero.title': 'Keys,<br />not accounts.',
    'hero.lead':
      'Keep passwords and secrets in an encrypted vault on this device. Choose your own storage for sync and approve every device that can open it.',
    'hero.open_nook': 'Open Nook',
    'hero.open_simple': 'Open Simple Vault',
    'hero.open_sentinel': 'Open Sentinel Vault',
    'extension.hero_link': 'Get the browser extension',
    'extension.footer_link': 'Browser extension',
    'extension.eyebrow': 'Browser extension',
    'extension.title': 'Fill passwords where you work.',
    'extension.description':
      'Fill passwords in Chrome or Brave with your approval. The extension pairs as its own protected device, exclusively with Simple Vault.',
    'extension.loading': 'Loading extension channel…',
    'extension.unavailable':
      'Extension installation is unavailable for this deployment.',
    'extension.channel': 'Channel',
    'extension.version': 'Version',
    'extension.add_store': 'Add to Chrome',
    'extension.download_zip': 'Download extension ZIP',
    'extension.store_note':
      'Production installs and updates through the Chrome Web Store. Brave can install the same listing.',
    'extension.manual_title': 'Install this preview manually',
    'extension.manual_download':
      'Download and unzip the channel-specific archive.',
    'extension.manual_extensions':
      'Open <code>chrome://extensions</code> in Chrome or Brave and enable Developer mode.',
    'extension.manual_load':
      'Choose Load unpacked and select the extracted folder.',
    'architecture.eyebrow': 'Architecture',
    'architecture.title': 'A vault architecture with no central keeper.',
    'architecture.identity_detail':
      'Each approved device has a protected age identity. Its private key is available only during an unlocked session.',
    'architecture.keys_detail':
      'Nook wraps each vault key separately for every approved device. Its device identity opens the matching envelope.',
    'architecture.sync_detail':
      'Your chosen storage provider carries encrypted events between devices. Vault access stays with the authorized devices.',
    'architecture.log_detail':
      'Signed, encrypted events preserve the history of changes and bring replicas of a vault back into sync.',
    'inventory.title': 'Explore the protocol.',
    'inventory.grid_label': 'Nook cryptographic primitives',
    'inventory.implemented': 'Implemented in Rust',
    'crypto.slip0039':
      'Nook splits a 256-bit Sentinel root into current-format, single-group SLIP-0039 mnemonic shares with checksums and recovery metadata.',
    'crypto.shamir':
      'The threshold foundation: divide secret material into distinct shares so only a valid quorum can reconstruct it.',
    'crypto.threshold':
      'A configurable T-of-N policy accepts any T distinct compatible shares from the enrolled N participants.',
    'crypto.hkdf':
      'Domain-separated HKDF-SHA256 expands existing secret material into independent keys for a specific Nook purpose.',
    'crypto.webauthn':
      'A user-verifying passkey ceremony produces PRF output in the browser; Nook consumes it in Rust and never persists the output.',
    'crypto.passkey_identity':
      'Nook derives the hybrid age identity from the WebAuthn PRF output and the credential’s user handle.',
    'crypto.x25519':
      'Nook combines X25519 and ML-KEM-768 to encrypt a vault key or recovery share for each device. Only the matching identity can open it.',
    'crypto.ed25519':
      'Ed25519 signs canonical vault-event bodies so peers can verify who authorized each immutable event.',
    'crypto.aes':
      'AES-256-GCM protects local device-identity records while detecting ciphertext or authenticated-metadata modification.',
    'crypto.pbkdf2':
      'The PIN fallback derives its local wrapping key with PBKDF2-SHA256 and stores the versioned parameters beside authenticated ciphertext.',
    'crypto.scrypt':
      'A keyring recovery passphrase is generated words; age scrypt seals the keyring recovery key under them, which can add a new device to the keyring.',
    'crypto.epochs':
      'Removing a device or a recovery passphrase starts new cryptographic epochs for future private event payloads.',
    'crypto.zeroize':
      'Sensitive roots, shares, PRF output, private identities, vault keys, and tokens are explicitly cleared when their Rust-owned lifetime ends.',
    'crypto.aead':
      'Authenticated associated data binds local envelopes to their format version and derivation parameters, not only to their ciphertext.',
    'crypto.sha256':
      'An event ID is the base64url SHA-256 digest of its canonical body, making immutable provider paths content-addressed.',
    'crypto.dag':
      'Signed event parents form a causal DAG that lets replicas verify history, detect concurrency, and converge without a central sequencer.',
    'crypto.age':
      'Nook uses age in Rust for hybrid device encryption and scrypt-based passphrase protection.',
  },
  ru: {
    'meta.title': 'Nook — Ключи, не аккаунты',
    'meta.description':
      'Nook — open-source клиентский менеджер паролей и секретов: зашифрованный vault остаётся под вашим контролем.',
    'language.label': 'Язык страницы',
    'theme.switch_dark': 'Включить тёмную тему',
    'theme.switch_light': 'Включить светлую тему',
    'nav.menu': 'Меню навигации',
    'nav.skip': 'Перейти к содержанию',
    'hero.simple_hint': 'Повседневные пароли',
    'hero.sentinel_hint': 'Секреты с кворумной защитой',
    'diagram.label': 'Узнать, как устроен доступ к хранилищу',
    'preview.example': 'Демо',
    'preview.personal': 'Личное хранилище',
    'preview.items': 'Записи хранилища',
    'preview.work_email': 'Рабочая почта',
    'preview.login': 'Логин',
    'preview.project_api': 'API проекта',
    'preview.api_key': 'Ключ API',
    'preview.travel': 'Данные для поездки',
    'preview.secure_note': 'Заметка',
    'preview.locations': 'Места хранения',
    'preview.this_browser': 'Этот браузер',
    'preview.local_copy': 'Зашифровано на устройстве',
    'preview.local': 'Локально',
    'preview.personal_sync': 'Личное облако',
    'preview.optional': 'По желанию',
    'preview.folder': 'Локальная папка',
    'preview.folder_copy': 'Зашифрованная копия',
    'preview.access': 'Доступ устройств',
    'preview.device_key': 'Ключ устройства добавлен',
    'preview.approved': 'Одобрено',
    'preview.laptop': 'Новый ноутбук',
    'preview.request': 'Ожидает вашего разрешения',
    'preview.pending': 'Ожидает',
    'preview.pairing': 'Подключается к Simple Vault',
    'preview.unpaired': 'Не подключено',
    'preview.match': 'Подходящий логин',
    'preview.approval': 'Для заполнения нужно разрешение',
    'diagram.browser': 'Ваш браузер',
    'diagram.storage': 'Ваше облако',
    'diagram.devices': 'Одобренные устройства',
    'diagram.browser_detail':
      'Ключ доступа или локальный PIN защищает ключ этого браузера. Если устройство авторизовано, его ключ открывает хранилище на нём.',
    'diagram.storage_detail':
      'Синхронизация необязательна. Ваше облако хранит зашифрованные копии и не может разрешить устройству доступ к хранилищу.',
    'diagram.devices_detail':
      'Каждому новому устройству нужно ваше разрешение. Расширение браузера подключается отдельно и только к Simple Vault.',
    'architecture.identity': 'Ключ устройства',
    'architecture.keys': 'Защищённые корневые ключи',
    'architecture.sync': 'Зашифрованная синхронизация',
    'architecture.log': 'История событий',
    'inventory.eyebrow': 'Криптография',
    'inventory.status': 'Реализация',
    'nav.label': 'Публичные страницы',
    'nav.open_app': 'Открыть Nook',
    'nav.open_nook': 'Открыть Nook',
    'nav.open_simple': 'Простой сейф',
    'nav.open_sentinel': 'Сейф Sentinel',
    'nav.architecture': 'Архитектура',
    'nav.cryptography': 'Криптография',
    'nav.privacy': 'Конфиденциальность',
    'nav.terms': 'Условия',
    'nav.source': 'Исходный код',
    'github.short': 'GitHub',
    'github.link_label': 'Открыть Nook на GitHub',
    'github.stars_label': 'Звёзды на GitHub',
    'hero.eyebrow': 'Локальный менеджер паролей',
    'hero.title': 'Ключи,<br />не аккаунты.',
    'hero.lead':
      'Храните пароли и секреты в зашифрованном хранилище на этом устройстве. Вы выбираете облако для синхронизации и одобряете каждое устройство, которое получит доступ.',
    'hero.open_nook': 'Открыть Nook',
    'hero.open_simple': 'Открыть простой сейф',
    'hero.open_sentinel': 'Открыть сейф Sentinel',
    'extension.hero_link': 'Установить расширение для браузера',
    'extension.footer_link': 'Расширение для браузера',
    'extension.eyebrow': 'Расширение браузера',
    'extension.title': 'Заполняйте пароли там, где работаете.',
    'extension.description':
      'Заполняйте пароли в Chrome или Brave с вашего разрешения. Расширение подключается как отдельное защищённое устройство и работает только с Simple Vault.',
    'extension.loading': 'Загрузка канала расширения…',
    'extension.unavailable':
      'Установка расширения недоступна для этого deployment.',
    'extension.channel': 'Канал',
    'extension.version': 'Версия',
    'extension.add_store': 'Добавить в Chrome',
    'extension.download_zip': 'Скачать ZIP расширения',
    'extension.store_note':
      'Production-версия устанавливается и обновляется через Chrome Web Store. В Brave используется та же страница.',
    'extension.manual_title': 'Установить эту preview-версию вручную',
    'extension.manual_download':
      'Скачайте и распакуйте архив для текущего канала.',
    'extension.manual_extensions':
      'Откройте <code>chrome://extensions</code> в Chrome или Brave и включите режим разработчика.',
    'extension.manual_load':
      'Нажмите «Загрузить распакованное расширение» и выберите распакованную папку.',
    'architecture.eyebrow': 'Архитектура',
    'architecture.title': 'Как устроено хранилище без центрального сервера.',
    'architecture.identity_detail':
      'У каждого одобренного устройства есть защищённый ключ age. Закрытый ключ доступен только во время разблокированного сеанса.',
    'architecture.keys_detail':
      'Nook отдельно шифрует ключ хранилища для каждого одобренного устройства. Расшифровать эту копию может ключ соответствующего устройства.',
    'architecture.sync_detail':
      'Выбранное вами облако передаёт зашифрованные события между устройствами. Доступ к хранилищу сохраняется у одобренных устройств.',
    'architecture.log_detail':
      'Подписанные зашифрованные события сохраняют историю изменений и согласуют копии хранилища.',
    'inventory.title': 'Как работает протокол.',
    'inventory.grid_label': 'Криптографические примитивы Nook',
    'inventory.implemented': 'Реализовано на Rust',
    'crypto.slip0039':
      'Nook разделяет 256-битный Sentinel root на SLIP-0039 mnemonic shares актуального формата: одна группа, checksums и recovery metadata.',
    'crypto.shamir':
      'Shamir Secret Sharing лежит в основе threshold-схемы: секрет делится на отдельные shares, и восстановить его может только допустимый quorum.',
    'crypto.threshold':
      'Настраиваемая T-of-N policy принимает любые T разных совместимых shares от N зарегистрированных участников.',
    'crypto.hkdf':
      'Domain-separated HKDF-SHA256 разворачивает существующий secret material в независимые keys для конкретной задачи Nook.',
    'crypto.webauthn':
      'Passkey ceremony с user verification выдаёт WebAuthn PRF output в браузере; Nook обрабатывает его в Rust и никогда не сохраняет.',
    'crypto.passkey_identity':
      'Nook получает гибридный ключ age из результата WebAuthn PRF и идентификатора пользователя, связанного с ключом доступа.',
    'crypto.x25519':
      'Nook сочетает X25519 и ML-KEM-768, чтобы зашифровать ключ хранилища или долю секрета для каждого устройства. Расшифровать их может только устройство с соответствующим ключом.',
    'crypto.ed25519':
      'Ed25519 подписывает canonical vault-event bodies, чтобы peers могли проверить автора каждого immutable event.',
    'crypto.aes':
      'AES-256-GCM защищает локальные device-identity records и обнаруживает изменение ciphertext или authenticated metadata.',
    'crypto.pbkdf2':
      'PIN fallback выводит локальный wrapping key через PBKDF2-SHA256 и хранит versioned parameters рядом с authenticated ciphertext.',
    'crypto.scrypt':
      'Фраза восстановления связки ключей состоит из сгенерированных слов; age scrypt запечатывает под ними recovery key связки, который может добавить в неё новое устройство.',
    'crypto.epochs':
      'Отзыв устройства или удаление фразы восстановления начинают новые cryptographic key epochs для будущих private event payloads.',
    'crypto.zeroize':
      'Sensitive roots, shares, PRF output, private identities, vault keys и tokens явно обнуляются по завершении их lifetime, контролируемого Rust.',
    'crypto.aead':
      'Authenticated associated data привязывает локальные envelopes к version и derivation parameters, а не только к ciphertext.',
    'crypto.sha256':
      'Event ID — это base64url SHA-256 digest canonical body, благодаря чему immutable provider paths становятся content-addressed.',
    'crypto.dag':
      'Подписанные event parents образуют causal DAG: replicas проверяют историю, обнаруживают concurrency и сходятся без central sequencer.',
    'crypto.age':
      'Nook использует библиотеку age на Rust для гибридного шифрования и защиты с помощью парольной фразы и scrypt.',
  },
}
