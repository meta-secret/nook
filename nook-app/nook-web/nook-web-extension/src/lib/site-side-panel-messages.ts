import { Schema } from 'effect'
import {
  SiteSidePanelOpenMessageType,
  type SiteSidePanelOpenKind,
} from './site-side-panel-message-types'

export {
  SiteSidePanelOpenKind,
  SiteSidePanelOpenMessageType,
} from './site-side-panel-message-types'

/**
 * A site page asks to show the Nook side panel beside it, for example to
 * unlock Nook after Sign in found it locked. Structural browser wire value.
 */
export class SiteSidePanelOpenMessage {
  private constructor() {}
  declare readonly type: SiteSidePanelOpenMessageType.NookSiteSidePanelOpen
  static decode<WireMessage>(message: WireMessage) {
    return Schema.decodeUnknownEffect(siteSidePanelOpenMessageSchema)(message)
  }
}

export type SiteSidePanelOpenResponse = {
  readonly kind: SiteSidePanelOpenKind
}

type SiteSidePanelOpenMessageSchemaFields = {
  type: Schema.Literal<SiteSidePanelOpenMessageType>
}
const siteSidePanelOpenMessageSchemaFields: SiteSidePanelOpenMessageSchemaFields =
  { type: Schema.Literal(SiteSidePanelOpenMessageType.NookSiteSidePanelOpen) }

const siteSidePanelOpenMessageSchema = Schema.Struct(
  siteSidePanelOpenMessageSchemaFields,
) satisfies Schema.Codec<SiteSidePanelOpenMessage>
