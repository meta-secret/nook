import { describe, expect, test } from 'vitest'
import { EnrollmentQrPresentation, enrollmentQrSize } from '$lib/enrollment/qr'

describe('EnrollmentQrPresentation', () => {
  test('draws the three finder patterns with four clear modules around a signed invite', () => {
    const symbol = EnrollmentQrPresentation.inviteSymbol('short test link')
    // Version 1 has 21 modules across; the margin adds eight.
    expect(symbol.size).toBe(29)
    expect(symbol.path.startsWith('M4 4h7v1h-7z')).toBe(true)
    expect(symbol.path).toContain('M18 4h7v1h-7z')
    expect(symbol.path).toContain('M4 24h7v1h-7z')
  })

  test('configures a styled enrollment QR with quartile correction', () => {
    const link = 'https://nook.example/#enroll=abc123'
    const options = new EnrollmentQrPresentation({
      enrollmentLink: link,
      dense: false,
    }).options

    expect(options.width).toBe(enrollmentQrSize)
    expect(options.height).toBe(enrollmentQrSize)
    expect(options.type).toBe('svg')
    expect(options.data).toBe(link)
    expect(options.margin).toBe(4)
    expect(options.qrOptions?.errorCorrectionLevel).toBe('Q')
    expect(options.dotsOptions?.type).toBe('dots')
    expect(options.cornersSquareOptions?.type).toBe('extra-rounded')
    expect(options.cornersDotOptions?.type).toBe('dot')
    expect(options.imageOptions?.hideBackgroundDots).toBe(true)
    expect(options.imageOptions?.imageSize).toBeLessThanOrEqual(0.13)
    expect(options.imageOptions?.margin).toBe(4)
    expect(options.image).toBe('/nook-qr-badge.png')
  })

  test('uses maximum capacity without a badge for dense member invitations', () => {
    const options = new EnrollmentQrPresentation({
      enrollmentLink: 'https://nook.example/app/#sentinel-onboard=x',
      dense: true,
    }).options

    expect(options.qrOptions?.errorCorrectionLevel).toBe('L')
    expect(Object.hasOwn(options, 'image')).toBe(false)
    expect(options.imageOptions?.imageSize).toBe(0)
  })

  test('drops the badge and keeps a long link within QR capacity', () => {
    const link = (length: number) =>
      'https://nook.example/#enroll=' + 'a'.repeat(length)
    const level = (enrollmentLink: string) => {
      const options = new EnrollmentQrPresentation({
        enrollmentLink,
        dense: false,
      }).options
      return [
        options.qrOptions?.errorCorrectionLevel,
        Object.hasOwn(options, 'image'),
      ]
    }

    expect(level(link(1600))).toEqual(['Q', true])
    expect(level(link(1700))).toEqual(['M', false])
    expect(level(link(2400))).toEqual(['L', false])
  })
})

test('uses the full UTF-8 byte length when deciding if the complete link fits a QR', () => {
  expect(EnrollmentQrPresentation.fits('a'.repeat(2953))).toBe(true)
  expect(EnrollmentQrPresentation.fits('a'.repeat(2954))).toBe(false)
  expect(EnrollmentQrPresentation.fits('é'.repeat(1477))).toBe(false)
})
