import {
  create_icloud_shared_storage_target,
  seal_auth_providers_for_device_public_key,
  type AuthProvidersSnapshot,
  type ProviderSecretText,
  type S3Connection,
  type StorageProvider,
} from '../../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm'
import { ProviderCredentialBuffer } from '../src/lib/provider-credential-staging'
import {
  LOCAL_S3_BUCKET,
  LOCAL_S3_ENDPOINT,
  LOCAL_S3_REGION,
  LocalS3Identity,
  localS3Credentials,
} from './local-s3'

export type VaultRowRequest = {
  readonly row: StorageProvider
  readonly storeId: string
}
export type ProviderRows = StorageProvider[]

/** Complete provider rows, one builder per stored variant. Each row is
 * unscoped, never synced, created at one time, with an id named after its
 * variant. Credentials are TEST-ONLY texts or the sealed fixture armor. */
export class ProviderRowFixture {
  static #sealedCredential?: ProviderSecretText

  /** Seal after WASM startup and reuse the same ciphertext for round trips. */
  static get SEALED(): ProviderSecretText {
    if (this.#sealedCredential) return this.#sealedCredential
    const snapshot: AuthProvidersSnapshot = {
      providers: [this.github(this.PLAINTEXT)],
      activeVaultStoreId: { state: 'unselected' },
    }
    const [row] = seal_auth_providers_for_device_public_key(
      this.SEALING_RECIPIENT,
      snapshot,
    ).providers
    if (row?.provider.type !== 'github')
      throw new Error('Expected a sealed GitHub provider fixture')
    this.#sealedCredential = row.provider.token
    return this.#sealedCredential
  }
  static readonly PLAINTEXT: ProviderSecretText =
    'TEST-ONLY-provider-credential-not-real'
  /** A second credential, for expected rows that must differ from the row
   * under test until both are wiped. */
  static readonly OTHER: ProviderSecretText =
    'TEST-ONLY-other-credential-not-real'
  /** Public hybrid recipient from the age 0.13.0 native PQ test vectors. */
  static readonly SEALING_RECIPIENT =
    'age1pq1x34nzsvr0rxjsgdn8zgyhfe8j7ceq5r9rdelkjuh3y235jzxshfg87pzf5zrqtzdxz95paef6caq5aapdmwjjqpjfdyxnzr2zampc3uxy0dg4z2n2gm9su72p0pc3u0jvev55l694v78snxg3yzvcl7yda0eyytqj6a0ec477lnhcy5hzpz4zq3pxanve4cn62gqj3pjy5lqj9c6kyj4v2z8alktn8zh99970x79gjkv7522hv9kfz35zsnxhsx8wwtmu9cy3ftzjgwcp4sshn3llnylnpdsyz5jm72vefv4x5vfwytrefxg4wq3mv42wcrvkj742479zrxzpvp2p3e9fed9f0739vcu80r7ma28qfhnvlv4gfzel9q654dj3zmuvvz893azhxdvs9fxd0r7jzchzcfcs5mkyyjxhw0n2z6dvp9yn9qfdp29h0azxqyjw6v7fhyuzj7zel0uq6j9rd7wgrpz7mf5dnj43jwsgvrc8qcnhy7tu6dkdujuxzkp9xj43xe8h92ktre2a3u3s8mm5mrp9nr9pwkgtz4mdlq9hgn4fps4k57ff6wddn2fy23t47sm20r8km8sd2pcyyafnet8f0dajsrlyjeah4n3mssr6aseevuuskdvq5lzguyvpgwpta742c6698vgutzqgny8usfg0w2he7kq5vyxjd0f9hqg8xk26y9e4th0gezq92q4cpp5p2y9hf5f2cje5l0c3sa3a2qxmm38pxxvhxh99yzmfz0zk7r2s64nnwjhkfgfr3gf8xnmppcgmaykvh5sh6g7vk9790rf8ws0axmr2t7z8aae5fq2029uvcn2ghgt4fu4wgwdc0k0cz52qkvwmuzj8p8k5jgf3xzk5zmrkavjekjrpeq408xz3zxazwkc6tyfmhayrkfpjhwtz5mp8j8guqe43k2q6m2kte03vrw27y3wmqyu5etmt9dnkwcnnpmu9gz9dekfhdevf42ucshphnrk38ra6hx8w5f8q5ru0xdhrjxmwqf6cused7zc5xvq43r0zscjglpwlptpwydhqw64xz7ptjdyeyzpq2zkxtmzg29gzjpvzva4d3l0cenn9xs297wf4y4ukwrunf57xj6pm7nvrkwvtrt8hwcmgv8x7ajw7258ugf9wvkmk4052ekg87tw5vnx8nq2swyzv77v8yqlwsenvamr0zssknwts8rrhfuwj7ykysnq9jxy0uv3kuyt22djszjdtvpz6d0s0kwh8ryynddzud92emeyvvyqktd0jtj7rvvg5gch25v8smlvny3kvn5gagyz475ze2y6q466xqmz2n3hs77lddeqyta2nch5k2u5yacuk9ywnwfdzvyejnucz724hj77hrrmakm7pr3kxsrxq22ejexlud9fy2kdqmkg5yncz7jm5wv2qjk5w5kvcpqsry2yqffh2la52dxfjkjq5rzhjzeyn6dupn0qwtyv7s4lwg3xdarsdlwe2y3tujy480y7z39q259fzx6jhd2j0f5hagqpcpees7hzc2yrk5cy788uk3s7qvp5cpepx24gvws3m2g433exgwppnkjscec8qu4y9z9r7vccexjcjaen42245lmgmxmuavg9alej92322gvvyy2t6267v09ch64y0m53jff0vjj96s0ypk60hr3jw4myd6m5hpn3xjstx7tl2szhpr5qe8jj08ydjc4wy2rch2fhuy3pdfjax5awe9j99ly5hkntzz9fe5zatgjvzdd0kgtxs25njnajyf6ssekp7gelxquusn4pt25czh3scj68kq79wdn5tgm6yvm9nzavrg043x3msnygf8dweknw5jmqd0uvny6ttsn09508k0c55zfnegrm9efhxpfqdkmhh6gjtqmwze9pyyzk3tlhl53k2ykx3qheyty7saeq0d3fzv49zc0k'
  static readonly CREATED_AT = '2026-11-01T00:00:00.000Z'

  static local() {
    return {
      id: 'local',
      label: 'This device',
      storeId: { state: 'unscoped' },
      syncCheckpoint: { state: 'neverSynced' },
      createdAt: ProviderRowFixture.CREATED_AT,
      provider: { type: 'local' },
    } satisfies StorageProvider
  }

  static localFolder() {
    return {
      id: 'local-folder',
      label: 'Local backup · Nook Backup',
      storeId: { state: 'unscoped' },
      syncCheckpoint: { state: 'neverSynced' },
      createdAt: ProviderRowFixture.CREATED_AT,
      provider: {
        type: 'local-folder',
        directoryName: 'Nook Backup',
        handleId: 'TEST-ONLY-folder-handle',
      },
    } satisfies StorageProvider
  }

  static github(credential: ProviderSecretText) {
    return {
      id: 'github',
      label: 'GitHub',
      storeId: { state: 'unscoped' },
      syncCheckpoint: { state: 'neverSynced' },
      createdAt: ProviderRowFixture.CREATED_AT,
      provider: {
        type: 'github',
        repository: { state: 'defaultRepository' },
        token: credential,
      },
    } satisfies StorageProvider
  }

  static googleDrive(credential: ProviderSecretText) {
    return {
      id: 'google-drive',
      label: 'Google Drive',
      storeId: { state: 'unscoped' },
      syncCheckpoint: { state: 'neverSynced' },
      createdAt: ProviderRowFixture.CREATED_AT,
      provider: {
        type: 'oauth-file',
        preset: 'google-drive',
        authorization: {
          accessToken: credential,
          expiresAt: '2030-01-01T00:00:00Z',
        },
        account: { state: 'unknown' },
        folderId: 'TEST-ONLY-drive-folder',
      },
    } satisfies StorageProvider
  }

  static icloud(credential: ProviderSecretText) {
    return {
      id: 'icloud',
      label: 'iCloud',
      storeId: { state: 'unscoped' },
      syncCheckpoint: { state: 'neverSynced' },
      createdAt: ProviderRowFixture.CREATED_AT,
      provider: {
        type: 'oauth-file',
        preset: 'icloud',
        webAuthToken: credential,
        account: { state: 'unknown' },
        shareTarget: create_icloud_shared_storage_target(
          'owner',
          'nook-zone',
          'owner-record',
          'root-record',
          'short-guid',
        ),
      },
    } satisfies StorageProvider
  }

  /** The S3 provider's connection on the local dev S3 server, as
   * `provider_wasm_args` carries it. */
  static s3Connection(credential: ProviderSecretText) {
    return {
      endpoint: LOCAL_S3_ENDPOINT,
      region: LOCAL_S3_REGION,
      bucket: LOCAL_S3_BUCKET,
      keyPrefix: { state: 'prefix', value: 'e2e' },
      accessKeyId: localS3Credentials(LocalS3Identity.DeviceA).accessKeyId,
      secretAccessKey: credential,
      // A spare key saved for invites holds a credential too.
      spareKeys: [
        {
          accessKeyId: localS3Credentials(LocalS3Identity.DeviceB).accessKeyId,
          secretAccessKey: credential,
        },
      ],
    } satisfies S3Connection
  }

  static s3(credential: ProviderSecretText) {
    return {
      id: 's3',
      label: `S3 · ${LOCAL_S3_BUCKET}/e2e`,
      storeId: { state: 'unscoped' },
      syncCheckpoint: { state: 'neverSynced' },
      createdAt: ProviderRowFixture.CREATED_AT,
      provider: { type: 's3', ...ProviderRowFixture.s3Connection(credential) },
    } satisfies StorageProvider
  }

  static inVault(request: VaultRowRequest): StorageProvider {
    return {
      ...request.row,
      storeId: { state: 'storeId', value: request.storeId },
    }
  }

  /** One row of each stored variant; credential-bearing rows hold `credential`. */
  static every(credential: ProviderSecretText) {
    return [
      ProviderRowFixture.local(),
      ProviderRowFixture.localFolder(),
      ProviderRowFixture.github(credential),
      ProviderRowFixture.googleDrive(credential),
      ProviderRowFixture.icloud(credential),
      ProviderRowFixture.s3(credential),
    ]
  }

  /** The rows as the production wipe leaves them: the expected value for a
   * path that must wipe. It never names the wipe value. */
  static afterWipe<Rows extends ProviderRows>(rows: Rows): Rows {
    new ProviderCredentialBuffer(rows).clear()
    return rows
  }
}
