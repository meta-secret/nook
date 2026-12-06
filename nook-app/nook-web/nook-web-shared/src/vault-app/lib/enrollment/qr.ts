import qrcode from "qrcode-generator";
import { ApplicationPath } from "$lib/runtime/routes";
import type { Options } from "qr-code-styling";

export const enrollmentQrSize = 360;

const ink = "#090b10";

/** Bytes the largest QR version holds at each error-correction level. */
const QUARTILE_BYTE_CAPACITY = 1663;
const MEDIUM_BYTE_CAPACITY = 2331;
const LOW_BYTE_CAPACITY = 2953;

enum QrErrorCorrection {
  Low = "L",
  Medium = "M",
  Quartile = "Q",
}

type EnrollmentQrCreationOptions = {
  readonly enrollmentLink: string;
  readonly dense: boolean;
};

export class EnrollmentQrPresentation {
  constructor(private readonly request: EnrollmentQrCreationOptions) {}

  static fits(link: string): boolean {
    return new TextEncoder().encode(link).length <= LOW_BYTE_CAPACITY;
  }

  /** One SVG unit per original module, including four white modules on each edge. */
  static inviteSymbol(link: string): { size: number; path: string } {
    const matrix = qrcode(0, "L");
    // Byte mode accepts a binary string; the link is encoded without URL normalization.
    const bytes = new TextEncoder().encode(link);
    matrix.addData(String.fromCharCode(...bytes), "Byte");
    matrix.make();

    const count = matrix.getModuleCount();
    const quietZone = 4;
    const runs: string[] = [];
    for (let row = 0; row < count; row++) {
      let start = 0;
      for (let column = 0; column <= count; column++) {
        if (column < count && matrix.isDark(row, column)) continue;
        const length = column - start;
        if (length > 0) {
          runs.push(
            `M${start + quietZone} ${row + quietZone}h${length}v1h-${length}z`,
          );
        }
        start = column + 1;
      }
    }
    return { size: count + 2 * quietZone, path: runs.join("") };
  }

  /** The badge needs quartile correction; a link too long for it keeps
   * the most correction that still fits, without the badge. */
  private get errorCorrection(): QrErrorCorrection {
    if (this.request.dense) return QrErrorCorrection.Low;
    const bytes = new TextEncoder().encode(this.request.enrollmentLink).length;
    if (bytes <= QUARTILE_BYTE_CAPACITY) return QrErrorCorrection.Quartile;
    return bytes <= MEDIUM_BYTE_CAPACITY
      ? QrErrorCorrection.Medium
      : QrErrorCorrection.Low;
  }

  get options(): Partial<Options> {
    const { enrollmentLink } = this.request;
    const errorCorrectionLevel = this.errorCorrection;
    const badge = errorCorrectionLevel === QrErrorCorrection.Quartile;
    return {
      width: enrollmentQrSize,
      height: enrollmentQrSize,
      type: "svg",
      shape: "square",
      data: enrollmentLink,
      margin: 4,
      qrOptions: {
        typeNumber: 0,
        mode: "Byte",
        errorCorrectionLevel,
      },
      ...(badge
        ? { image: ApplicationPath.current.link("/nook-qr-badge.png") }
        : {}),
      imageOptions: {
        hideBackgroundDots: true,
        imageSize: badge ? 0.13 : 0,
        margin: 4,
        saveAsBlob: false,
      },
      dotsOptions: {
        color: ink,
        type: this.request.dense ? "square" : "dots",
      },
      cornersSquareOptions: {
        color: ink,
        type: this.request.dense ? "square" : "extra-rounded",
      },
      cornersDotOptions: {
        color: ink,
        type: this.request.dense ? "square" : "dot",
      },
      backgroundOptions: {
        color: "#ffffff",
        round: 0.08,
      },
    } satisfies Partial<Options>;
  }
}
