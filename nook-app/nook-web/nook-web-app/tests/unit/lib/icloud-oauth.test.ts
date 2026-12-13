import { ok, err } from 'neverthrow'
import { OAuthFailure, OAuthFailureKind } from '$lib/auth/oauth-failure'
import { cloudKitRuntime } from '$lib/auth/icloud/cloudkit-runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ICloudAccountNameKind,
  iCloudOAuthSession,
} from '$lib/auth/icloud/oauth'
import { ICloudOAuthTestFixture } from './icloud-oauth-test-fixture'

import {
  ICLOUD_CONTAINER_ID,
  ICLOUD_ENVIRONMENT,
} from '$lib/auth/icloud/config'

describe('icloud-oauth', () => {
  it('is configured for production CloudKit on nokey.sh', () => {
    expect(iCloudOAuthSession.isICloudOAuthConfigured()).toBe(true)
    expect(ICLOUD_CONTAINER_ID).toBe('iCloud.metasecret.project.com')
    expect(ICLOUD_ENVIRONMENT).toBe('production')
  })

  it('maps a web-auth answer to the iCloud sign-in Rust keeps', () => {
    expect(
      iCloudOAuthSession.iCloudAccess({
        accessToken: 'ck-web-auth-token',
        accountName: {
          kind: ICloudAccountNameKind.Available,
          value: 'Apple User',
        },
      }),
    ).toEqual({
      webAuthToken: 'ck-web-auth-token',
      account: { state: 'email', email: 'Apple User' },
    })
    expect(
      iCloudOAuthSession.iCloudAccess({
        accessToken: 'ck-web-auth-token',
        accountName: { kind: ICloudAccountNameKind.Unavailable },
      }).account,
    ).toEqual({ state: 'unknown' })
  })

  describe('shared CloudKit target', () => {
    beforeEach(() => {
      iCloudOAuthSession.releaseICloudSignIn()
      sessionStorage.clear()
      vi.stubGlobal('CloudKit', {
        configure: vi.fn(),
        getDefaultContainer: vi.fn(),
      })
    })

    afterEach(() => {
      iCloudOAuthSession.releaseICloudSignIn()
      vi.unstubAllGlobals()
      vi.restoreAllMocks()
      sessionStorage.clear()
    })

    it('limits the in-memory token to the active Apple control and its container', async () => {
      const setUpAuth = ICloudOAuthTestFixture.resolvedSignedOutIdentity()
      const container: Parameters<
        typeof ICloudOAuthTestFixture.useContainer
      >[0] = { setUpAuth, whenUserSignsIn: vi.fn() }
      ICloudOAuthTestFixture.useContainer(container)
      await iCloudOAuthSession.prepareICloudSignInControl()
      cloudKitRuntime.handoff.putToken(ICLOUD_CONTAINER_ID, ' accepted ')
      cloudKitRuntime.handoff.putToken('other', 'foreign')
      expect(cloudKitRuntime.handoff.getToken(ICLOUD_CONTAINER_ID)).toBe(
        'accepted',
      )
      expect(cloudKitRuntime.handoff.getToken('other')).not.toEqual(
        expect.any(String),
      )
      expect(sessionStorage.length).toBe(0)
      cloudKitRuntime.handoff.putToken(ICLOUD_CONTAINER_ID, '')
      expect(iCloudOAuthSession.enrollmentTokenCurrent('accepted')).toBe(false)
      cloudKitRuntime.handoff.putToken(ICLOUD_CONTAINER_ID, 'replacement')
      iCloudOAuthSession.releaseICloudSignIn()
      expect(iCloudOAuthSession.enrollmentTokenCurrent('replacement')).toBe(
        false,
      )
    })

    it('stops consulting the provider cookie when the enrollment control closes', async () => {
      const setUpAuth = ICloudOAuthTestFixture.resolvedSignedOutIdentity()
      const container: Parameters<
        typeof ICloudOAuthTestFixture.useContainer
      >[0] = { setUpAuth, whenUserSignsIn: vi.fn() }
      ICloudOAuthTestFixture.useContainer(container)
      vi.spyOn(document, 'cookie', 'get').mockReturnValue(
        'ckWebAuthToken=apple',
      )
      await iCloudOAuthSession.prepareICloudSignInControl()
      expect(iCloudOAuthSession.enrollmentTokenCurrent('apple')).toBe(true)
      window.dispatchEvent(new Event('pagehide'))
      expect(iCloudOAuthSession.enrollmentTokenCurrent('apple')).toBe(false)
    })

    it('reads the authenticated recipient email and refuses an unverified display name', async () => {
      const fetchCurrentUserIdentity = vi
        .fn()
        .mockResolvedValueOnce({
          userRecordName: 'current',
          lookupInfo: { emailAddress: 'member@example.com' },
        })
        .mockResolvedValueOnce({
          userRecordName: 'current',
          nameComponents: { givenName: 'member@example.com' },
        })
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn(),
        whenUserSignsIn: vi.fn(),
        fetchCurrentUserIdentity,
      })
      await iCloudOAuthSession.prepareICloudSignInControl()
      cloudKitRuntime.handoff.putToken(ICLOUD_CONTAINER_ID, 'receiver-access')
      expect(
        (await iCloudOAuthSession.currentEnrollmentAccess())._unsafeUnwrap()
          .account,
      ).toEqual({ state: 'email', email: 'member@example.com' })
      expect(
        (await iCloudOAuthSession.currentEnrollmentAccess())._unsafeUnwrap()
          .account,
      ).toEqual({ state: 'unknown' })
    })

    it('does not accept a shared zone after the receiving flow was cancelled during preview', async () => {
      let active = true
      const acceptShares = vi.fn()
      const fetchRecordInfos = vi.fn().mockImplementation(async () => {
        active = false
        return { results: [] }
      })
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn(),
        whenUserSignsIn: vi.fn(),
        fetchCurrentUserIdentity: vi
          .fn()
          .mockResolvedValue({ userRecordName: 'recipient' }),
        acceptShares,
        fetchRecordInfos,
      })
      await iCloudOAuthSession.prepareICloudSignInControl()
      cloudKitRuntime.handoff.putToken(ICLOUD_CONTAINER_ID, 'receiver-access')
      const result = await iCloudOAuthSession.acceptICloudSharedVault({
        shareReference: 'share-guid',
        token: 'receiver-access',
        current: () => active,
      })
      expect(result.isErr()).toBe(true)
      expect(fetchRecordInfos).toHaveBeenCalledOnce()
      expect(acceptShares).not.toHaveBeenCalled()
    })

    it('retries SDK initialization after a failed network load', async () => {
      const sdk = ICloudOAuthTestFixture.cloudKit()
      const load = vi
        .spyOn(cloudKitRuntime, 'loadCloudKitScript')
        .mockResolvedValueOnce(
          err(new OAuthFailure(OAuthFailureKind.CloudKitScript)),
        )
        .mockResolvedValueOnce(ok(sdk))
      expect((await iCloudOAuthSession.initICloudAuth()).isErr()).toBe(true)
      expect(await iCloudOAuthSession.initICloudAuth()).toEqual(ok(sdk))
      expect(load).toHaveBeenCalledTimes(2)
    })

    it('creates a private custom zone and a private account share for the owner', async () => {
      vi.spyOn(crypto, 'randomUUID').mockReturnValue(
        '11111111-1111-4111-8111-111111111111',
      )
      const saveRecordZones = vi.fn().mockResolvedValue({})
      const saveRecords = vi.fn().mockResolvedValue({
        records: [
          {
            recordType: 'NookLogEvent',
            recordName: 'nook-root-11111111-1111-4111-8111-111111111111',
            shortGUID: 'share-guid',
          },
        ],
      })
      const shareWithUI = vi.fn().mockResolvedValue({})
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn().mockResolvedValue({
          userRecordName: 'owner-record',
        }),
        whenUserSignsIn: vi.fn(),
        privateCloudDatabase: {
          saveRecordZones,
          saveRecords,
          shareWithUI,
          fetchRecords: vi.fn(),
        },
      })

      const target =
        await iCloudOAuthSession.createICloudSharedVault('nook-events')

      expect(saveRecordZones).toHaveBeenCalledWith([
        {
          zoneName: 'nook-shared-11111111-1111-4111-8111-111111111111',
        },
      ])
      expect(saveRecords).toHaveBeenCalledWith(
        expect.objectContaining({
          recordType: 'NookLogEvent',
          createShortGUID: true,
        }),
        {
          zoneID: 'nook-shared-11111111-1111-4111-8111-111111111111',
        },
      )
      expect(shareWithUI).toHaveBeenCalledWith(
        expect.objectContaining({
          shareTitle: 'nook-events',
          supportedAccess: ['PRIVATE'],
          supportedPermissions: ['READ_WRITE'],
        }),
      )
      expect(target).toMatchObject(
        ok({
          role: 'owner',
          ownerRecordName: 'owner-record',
          rootRecordName: 'nook-root-11111111-1111-4111-8111-111111111111',
          shortGuid: 'share-guid',
        }),
      )
      if (target.isErr()) return
      expect(target.value.storageTargetId).toContain('icloud-share-v1:')
      expect(target.value.storageTargetId).not.toContain('ck-web-auth-token')
    })

    it('keeps an absent current identity signed out', async () => {
      const saveRecordZones = vi.fn()
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: ICloudOAuthTestFixture.resolvedSignedOutIdentity(),
        whenUserSignsIn: vi.fn(),
        fetchCurrentUserIdentity:
          ICloudOAuthTestFixture.resolvedSignedOutIdentity(),
        privateCloudDatabase: {
          saveRecordZones,
          saveRecords: vi.fn(),
          shareWithUI: vi.fn(),
          fetchRecords: vi.fn(),
        },
      })

      await expect(
        iCloudOAuthSession.createICloudSharedVault('nook-events'),
      ).resolves.toEqual(
        err(new OAuthFailure(OAuthFailureKind.SharedSignInRequired)),
      )
      expect(saveRecordZones).not.toHaveBeenCalled()
    })

    it('reads share participants through the database that owns the zone', async () => {
      const fetchRecords = vi
        .fn()
        .mockResolvedValueOnce({
          records: [
            {
              recordType: 'NookLogEvent',
              recordName: 'shared-root',
              share: { recordName: 'share-record' },
            },
          ],
        })
        .mockResolvedValueOnce({
          records: [
            {
              recordType: 'cloudkit.share',
              recordName: 'share-record',
              participants: [
                {
                  participantId: 'owner-participant',
                  type: 'OWNER',
                  permission: 'READ_WRITE',
                  acceptanceStatus: 'ACCEPTED',
                  userIdentity: {
                    lookupInfo: { emailAddress: 'owner@icloud.com' },
                  },
                },
                {
                  participantId: 'member-participant',
                  type: 'PRIVATE_USER',
                  permission: 'READ_WRITE',
                  acceptanceStatus: 'INVITED',
                },
              ],
            },
          ],
        })
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn(),
        whenUserSignsIn: vi.fn(),
        privateCloudDatabase: {
          saveRecordZones: vi.fn(),
          saveRecords: vi.fn(),
          shareWithUI: vi.fn(),
          fetchRecords,
        },
      })

      const share = await iCloudOAuthSession.fetchShareParticipants({
        role: 'owner',
        zoneName: 'shared-zone',
        ownerRecordName: 'owner-record',
        rootRecordName: 'shared-root',
        shortGuid: 'share-guid',
      })

      const zone = {
        zoneID: { zoneName: 'shared-zone', ownerRecordName: 'owner-record' },
      }
      expect(fetchRecords).toHaveBeenNthCalledWith(
        1,
        [{ recordName: 'shared-root' }],
        zone,
      )
      expect(fetchRecords).toHaveBeenNthCalledWith(
        2,
        [{ recordName: 'share-record' }],
        zone,
      )
      expect(share).toEqual(
        ok({
          participants: [
            {
              participantId: 'owner-participant',
              type: 'OWNER',
              permission: 'READ_WRITE',
              acceptanceStatus: 'ACCEPTED',
              emailAddress: 'owner@icloud.com',
            },
            {
              participantId: 'member-participant',
              type: 'PRIVATE_USER',
              permission: 'READ_WRITE',
              acceptanceStatus: 'INVITED',
              emailAddress: '',
            },
          ],
        }),
      )
    })

    it('fails visibly when the share root has no share record', async () => {
      const fetchRecords = vi.fn().mockResolvedValue({
        records: [{ recordType: 'NookLogEvent', recordName: 'shared-root' }],
      })
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn(),
        whenUserSignsIn: vi.fn(),
        sharedCloudDatabase: {
          saveRecordZones: vi.fn(),
          saveRecords: vi.fn(),
          shareWithUI: vi.fn(),
          fetchRecords,
        },
      })

      await expect(
        iCloudOAuthSession.fetchShareParticipants({
          role: 'participant',
          zoneName: 'shared-zone',
          ownerRecordName: 'owner-record',
          rootRecordName: 'shared-root',
          shortGuid: 'share-guid',
        }),
      ).resolves.toEqual(
        err(new OAuthFailure(OAuthFailureKind.SharedLocationMissing)),
      )
    })

    it('accepts the share and persists participant shared-database routing', async () => {
      const fetchRecordInfos = vi.fn().mockResolvedValue({
        results: [{ participantStatus: 'INVITED' }],
      })
      const acceptShares = vi.fn().mockResolvedValue({
        results: [
          {
            zoneID: {
              zoneName: 'shared-zone',
              ownerRecordName: 'owner-record',
            },
            rootRecordName: 'shared-root',
          },
        ],
      })
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn(),
        whenUserSignsIn: vi.fn(),
        acceptShares,
        fetchRecordInfos,
      })

      const target = await iCloudOAuthSession.acceptICloudSharedVault(
        'https://www.icloud.com/share/share-guid',
      )

      expect(fetchRecordInfos).toHaveBeenCalledWith(['share-guid'])
      expect(acceptShares).toHaveBeenCalledWith(['share-guid'])
      expect(target).toMatchObject(
        ok({
          role: 'participant',
          zoneName: 'shared-zone',
          ownerRecordName: 'owner-record',
          rootRecordName: 'shared-root',
          shortGuid: 'share-guid',
        }),
      )
      if (target.isErr()) return
      expect(target.value.storageTargetId).toContain('icloud-share-v1:')
      expect(target.value.storageTargetId).not.toContain('ck-web-auth-token')
    })

    it('reuses metadata for a share this account already accepted', async () => {
      const acceptShares = vi.fn()
      const fetchRecordInfos = vi.fn().mockResolvedValue({
        results: [
          {
            participantStatus: 'ACCEPTED',
            zoneID: {
              zoneName: 'shared-zone',
              ownerRecordName: 'owner-record',
            },
            rootRecordName: 'shared-root',
          },
        ],
      })
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn(),
        whenUserSignsIn: vi.fn(),
        acceptShares,
        fetchRecordInfos,
      })

      await expect(
        iCloudOAuthSession.acceptICloudSharedVault('share-guid'),
      ).resolves.toMatchObject(
        ok({
          role: 'participant',
          zoneName: 'shared-zone',
          rootRecordName: 'shared-root',
        }),
      )
      expect(acceptShares).not.toHaveBeenCalled()
    })

    it('preserves owner private-database routing on owner-device enrollment', async () => {
      const acceptShares = vi.fn()
      ICloudOAuthTestFixture.useContainer({
        setUpAuth: vi.fn().mockResolvedValue({
          userRecordName: 'owner-record',
        }),
        whenUserSignsIn: vi.fn(),
        fetchCurrentUserIdentity: vi.fn().mockResolvedValue({
          userRecordName: 'owner-record',
        }),
        acceptShares,
      })

      const target = await iCloudOAuthSession.acceptICloudSharedVault(
        'icloud-share-v1:{"role":"owner","zoneName":"shared-zone","ownerRecordName":"owner-record","rootRecordName":"shared-root","shortGuid":"share-guid"}',
      )

      expect(target).toMatchObject(
        ok({
          role: 'owner',
          zoneName: 'shared-zone',
          ownerRecordName: 'owner-record',
          rootRecordName: 'shared-root',
          shortGuid: 'share-guid',
        }),
      )
      expect(acceptShares).not.toHaveBeenCalled()
    })
  })
})
