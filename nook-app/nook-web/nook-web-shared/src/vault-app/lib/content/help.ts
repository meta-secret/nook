import { I18N_KEYS, type I18nKey } from "../../../generated/i18n-keys";
import { HELP_EXPORT_FORMATS } from "./help-data";

export enum HelpGroupId {
  Start = "start",
  Vaults = "vaults",
  Devices = "devices",
  Safety = "safety",
}

export enum HelpArticleId {
  HowItWorks = "how-it-works",
  Create = "create",
  Sentinel = "sentinel",
  Unlock = "unlock",
  Switch = "switch",
  Save = "save",
  Import = "import",
  Export = "export",
  Extension = "extension",
  Sync = "sync",
  Invite = "invite",
  Receive = "receive",
  Join = "join",
  Conflicts = "conflicts",
  Recover = "recover",
  Lost = "lost",
  Privacy = "privacy",
  Technical = "technical",
}

export type HelpArticle = {
  readonly visual: HelpVisual;
  readonly id: HelpArticleId;
  readonly title: string;
  readonly intro: string;
  readonly steps: readonly string[];
  readonly tip?: string;
  readonly related: readonly HelpArticleId[];
};

export type HelpGroup = {
  readonly id: HelpGroupId;
  readonly title: string;
  readonly articles: readonly HelpArticle[];
};

export type HelpCatalogRequest = {
  readonly translate: (key: I18nKey) => string;
  readonly sentinel: boolean;
};

export type HelpSearchRequest = {
  readonly groups: readonly HelpGroup[];
  readonly query: string;
};

type HelpVisualRequest = Pick<HelpCatalogRequest, "translate"> & {
  readonly id: HelpArticleId;
};

// Rendering and local search share the same localized words, including format names.
function helpVisual({ id, translate }: HelpVisualRequest) {
  switch (id) {
    case HelpArticleId.HowItWorks:
      return {
        id,
        labels: {
          deviceKey: translate(I18N_KEYS.HelpVisualDeviceKey),
          keyring: translate(I18N_KEYS.HelpVisualKeyring),
          vaults: translate(I18N_KEYS.HelpVisualVaults),
        },
      } as const;
    case HelpArticleId.Create:
      return {
        id,
        labels: {
          passkey: translate(I18N_KEYS.HelpVisualPasskey),
          cloudSync: translate(I18N_KEYS.HelpVisualCloudSync),
          or: translate(I18N_KEYS.HelpVisualOr),
          localOnly: translate(I18N_KEYS.HelpVisualLocalOnly),
        },
      } as const;
    case HelpArticleId.Sentinel:
      return {
        id,
        labels: {
          threshold: translate(I18N_KEYS.HelpVisualThreshold),
          unlocked: translate(I18N_KEYS.HelpVisualUnlocked),
        },
      } as const;
    case HelpArticleId.Unlock:
      return {
        id,
        labels: {
          browserProfile: translate(I18N_KEYS.HelpVisualBrowserProfile),
          and: translate(I18N_KEYS.HelpVisualAnd),
          originalPasskey: translate(I18N_KEYS.HelpVisualOriginalPasskey),
        },
      } as const;
    case HelpArticleId.Switch:
      return {
        id,
        labels: {
          selectedKeyring: translate(I18N_KEYS.HelpVisualSelectedKeyring),
          otherKeyring: translate(I18N_KEYS.HelpVisualOtherKeyring),
        },
      } as const;
    case HelpArticleId.Save:
      return {
        id,
        labels: {
          login: translate(I18N_KEYS.HelpVisualLogin),
          savedLogin: translate(I18N_KEYS.HelpVisualSavedLogin),
        },
      } as const;
    case HelpArticleId.Import:
      return {
        id,
        labels: {
          managerFile: translate(I18N_KEYS.HelpVisualManagerFile),
          googleAuthenticatorImportSource: translate(
            I18N_KEYS.GoogleAuthenticatorImportSource,
          ),
          qrSet: translate(I18N_KEYS.HelpVisualQrSet),
          or: translate(I18N_KEYS.HelpVisualOr),
          destination: translate(I18N_KEYS.HelpVisualDestination),
        },
      } as const;
    case HelpArticleId.Export:
      return {
        id,
        labels: {
          source: translate(I18N_KEYS.HelpVisualSource),
          format: translate(I18N_KEYS.HelpVisualFormat),
        },
        formats: HELP_EXPORT_FORMATS.map((row) => ({
          sources: row.sources.map((source) => translate(source)),
          format: translate(row.format),
        })),
      } as const;
    case HelpArticleId.Extension:
      return {
        id,
        labels: {
          savedLogin: translate(I18N_KEYS.HelpVisualSavedLogin),
          exampleSite: translate(I18N_KEYS.HelpVisualExampleSite),
          matchingSite: translate(I18N_KEYS.HelpVisualMatchingSite),
          fillAvailable: translate(I18N_KEYS.HelpVisualFillAvailable),
          otherSite: translate(I18N_KEYS.HelpVisualOtherSite),
          otherDomain: translate(I18N_KEYS.HelpVisualOtherDomain),
          noFill: translate(I18N_KEYS.HelpVisualNoFill),
        },
      } as const;
    case HelpArticleId.Sync:
      return {
        id,
        labels: {
          myDevice: translate(I18N_KEYS.FirstRunGuideMyDevice),
          myCloud: translate(I18N_KEYS.FirstRunGuideMyCloud),
          myOtherDevices: translate(I18N_KEYS.FirstRunGuideAnotherDevice),
        },
      } as const;
    case HelpArticleId.Invite:
      return {
        id,
        labels: {
          inviteLink: translate(I18N_KEYS.HelpVisualInviteLink),
          inviteWords: translate(I18N_KEYS.HelpVisualInviteWords),
          separateChannels: translate(I18N_KEYS.HelpVisualSeparateChannels),
        },
      } as const;
    case HelpArticleId.Receive:
      return {
        id,
        labels: {
          openLink: translate(I18N_KEYS.HelpVisualOpenLink),
          enterWords: translate(I18N_KEYS.HelpVisualEnterWords),
          syncVault: translate(I18N_KEYS.HelpVisualSyncVault),
        },
      } as const;
    case HelpArticleId.Join:
      return {
        id,
        labels: {
          requestDevice: translate(I18N_KEYS.HelpVisualRequestDevice),
          approvingDevice: translate(I18N_KEYS.HelpVisualApprovingDevice),
          request: translate(I18N_KEYS.HelpVisualRequest),
          approve: translate(I18N_KEYS.HelpVisualApprove),
          checkAccess: translate(I18N_KEYS.HelpVisualCheckAccess),
        },
      } as const;
    case HelpArticleId.Conflicts:
      return {
        id,
        labels: {
          original: translate(I18N_KEYS.HelpVisualOriginal),
          edits: translate(I18N_KEYS.HelpVisualEdits),
          keepOne: translate(I18N_KEYS.HelpVisualKeepOne),
        },
      } as const;
    case HelpArticleId.Recover:
      return {
        id,
        labels: {
          recoveryWords: translate(I18N_KEYS.HelpVisualRecoveryWords),
          and: translate(I18N_KEYS.HelpVisualAnd),
          encryptedData: translate(I18N_KEYS.HelpVisualEncryptedData),
          keyring: translate(I18N_KEYS.HelpVisualKeyring),
        },
      } as const;
    case HelpArticleId.Lost:
      return {
        id,
        labels: {
          trustedDevice: translate(I18N_KEYS.HelpVisualTrustedDevice),
          removeAccess: translate(I18N_KEYS.HelpVisualRemoveAccess),
          lostDevice: translate(I18N_KEYS.HelpVisualLostDevice),
        },
      } as const;
    case HelpArticleId.Privacy:
      return {
        id,
        labels: {
          onDevice: translate(I18N_KEYS.HelpVisualOnDevice),
          inCloud: translate(I18N_KEYS.HelpVisualInCloud),
        },
      } as const;
    case HelpArticleId.Technical:
      return {
        id,
        labels: {
          encryptHere: translate(I18N_KEYS.HelpVisualEncryptHere),
          signedChanges: translate(I18N_KEYS.HelpVisualSignedChanges),
          verifyHere: translate(I18N_KEYS.HelpVisualVerifyHere),
        },
      } as const;
  }
}
type HelpVisual = ReturnType<typeof helpVisual>;

function visualText(visual: HelpVisual): readonly string[] {
  const labels = Object.values(visual.labels);
  if (visual.id !== HelpArticleId.Export) return labels;
  return [
    ...labels,
    ...visual.formats.flatMap((row) => [...row.sources, row.format]),
  ];
}

type ArticleContent = {
  readonly id: HelpArticleId;
  readonly title: I18nKey;
  readonly intro: I18nKey;
  readonly steps: readonly I18nKey[];
  readonly tip: I18nKey;
  readonly related: readonly HelpArticleId[];
};

type GroupContent = {
  readonly id: HelpGroupId;
  readonly title: I18nKey;
  readonly articles: readonly ArticleContent[];
};

const groups: readonly GroupContent[] = [
  {
    id: HelpGroupId.Start,
    title: I18N_KEYS.HelpGroupsStart,
    articles: [
      {
        id: HelpArticleId.HowItWorks,
        title: I18N_KEYS.HelpArticlesHowItWorksTitle,
        intro: I18N_KEYS.HelpArticlesHowItWorksIntro,
        steps: [
          I18N_KEYS.HelpArticlesHowItWorksStep1,
          I18N_KEYS.HelpArticlesHowItWorksStep2,
          I18N_KEYS.HelpArticlesHowItWorksStep3,
        ],
        tip: I18N_KEYS.HelpArticlesHowItWorksTip,
        related: [
          HelpArticleId.Create,
          HelpArticleId.Sentinel,
          HelpArticleId.Sync,
          HelpArticleId.Technical,
        ],
      },
      {
        id: HelpArticleId.Create,
        title: I18N_KEYS.HelpArticlesCreateTitle,
        intro: I18N_KEYS.HelpArticlesCreateIntro,
        steps: [
          I18N_KEYS.HelpArticlesCreateStep1,
          I18N_KEYS.HelpArticlesCreateStep2,
          I18N_KEYS.HelpArticlesCreateStep3,
        ],
        tip: I18N_KEYS.HelpArticlesCreateTip,
        related: [HelpArticleId.Unlock, HelpArticleId.Save, HelpArticleId.Sync],
      },
      {
        id: HelpArticleId.Sentinel,
        title: I18N_KEYS.HelpArticlesSentinelTitle,
        intro: I18N_KEYS.HelpArticlesSentinelIntro,
        steps: [
          I18N_KEYS.HelpArticlesSentinelStep1,
          I18N_KEYS.HelpArticlesSentinelStep2,
          I18N_KEYS.HelpArticlesSentinelStep3,
        ],
        tip: I18N_KEYS.HelpArticlesSentinelTip,
        related: [HelpArticleId.Save, HelpArticleId.Recover],
      },
      {
        id: HelpArticleId.Unlock,
        title: I18N_KEYS.HelpArticlesUnlockTitle,
        intro: I18N_KEYS.HelpArticlesUnlockIntro,
        steps: [
          I18N_KEYS.HelpArticlesUnlockStep1,
          I18N_KEYS.HelpArticlesUnlockStep2,
          I18N_KEYS.HelpArticlesUnlockStep3,
        ],
        tip: I18N_KEYS.HelpArticlesUnlockTip,
        related: [HelpArticleId.Recover, HelpArticleId.Switch],
      },
      {
        id: HelpArticleId.Switch,
        title: I18N_KEYS.HelpArticlesSwitchTitle,
        intro: I18N_KEYS.HelpArticlesSwitchIntro,
        steps: [
          I18N_KEYS.HelpArticlesSwitchStep1,
          I18N_KEYS.HelpArticlesSwitchStep2,
          I18N_KEYS.HelpArticlesSwitchStep3,
        ],
        tip: I18N_KEYS.HelpArticlesSwitchTip,
        related: [HelpArticleId.Create, HelpArticleId.Join],
      },
    ],
  },
  {
    id: HelpGroupId.Vaults,
    title: I18N_KEYS.HelpGroupsVaults,
    articles: [
      {
        id: HelpArticleId.Save,
        title: I18N_KEYS.HelpArticlesSaveTitle,
        intro: I18N_KEYS.HelpArticlesSaveIntro,
        steps: [
          I18N_KEYS.HelpArticlesSaveStep1,
          I18N_KEYS.HelpArticlesSaveStep2,
          I18N_KEYS.HelpArticlesSaveStep3,
        ],
        tip: I18N_KEYS.HelpArticlesSaveTip,
        related: [
          HelpArticleId.Import,
          HelpArticleId.Extension,
          HelpArticleId.Sentinel,
        ],
      },
      {
        id: HelpArticleId.Import,
        title: I18N_KEYS.HelpArticlesImportTitle,
        intro: I18N_KEYS.HelpArticlesImportIntro,
        steps: [
          I18N_KEYS.HelpArticlesImportStep1,
          I18N_KEYS.HelpArticlesImportStep2,
          I18N_KEYS.HelpArticlesImportStep3,
        ],
        tip: I18N_KEYS.HelpArticlesImportTip,
        related: [HelpArticleId.Save, HelpArticleId.Export],
      },
      {
        id: HelpArticleId.Export,
        title: I18N_KEYS.HelpArticlesExportTitle,
        intro: I18N_KEYS.HelpArticlesExportIntro,
        steps: [
          I18N_KEYS.HelpArticlesExportStep1,
          I18N_KEYS.HelpArticlesExportStep2,
          I18N_KEYS.HelpArticlesExportStep3,
        ],
        tip: I18N_KEYS.HelpArticlesExportTip,
        related: [HelpArticleId.Import, HelpArticleId.Privacy],
      },
      {
        id: HelpArticleId.Extension,
        title: I18N_KEYS.HelpArticlesExtensionTitle,
        intro: I18N_KEYS.HelpArticlesExtensionIntro,
        steps: [
          I18N_KEYS.HelpArticlesExtensionStep1,
          I18N_KEYS.HelpArticlesExtensionStep2,
          I18N_KEYS.HelpArticlesExtensionStep3,
        ],
        tip: I18N_KEYS.HelpArticlesExtensionTip,
        related: [HelpArticleId.Invite, HelpArticleId.Unlock],
      },
    ],
  },
  {
    id: HelpGroupId.Devices,
    title: I18N_KEYS.HelpGroupsDevices,
    articles: [
      {
        id: HelpArticleId.Sync,
        title: I18N_KEYS.HelpArticlesSyncTitle,
        intro: I18N_KEYS.HelpArticlesSyncIntro,
        steps: [
          I18N_KEYS.HelpArticlesSyncStep1,
          I18N_KEYS.HelpArticlesSyncStep2,
          I18N_KEYS.HelpArticlesSyncStep3,
        ],
        tip: I18N_KEYS.HelpArticlesSyncTip,
        related: [HelpArticleId.Invite, HelpArticleId.Conflicts],
      },
      {
        id: HelpArticleId.Invite,
        title: I18N_KEYS.HelpArticlesInviteTitle,
        intro: I18N_KEYS.HelpArticlesInviteIntro,
        steps: [
          I18N_KEYS.HelpArticlesInviteStep1,
          I18N_KEYS.HelpArticlesInviteStep2,
          I18N_KEYS.HelpArticlesInviteStep3,
        ],
        tip: I18N_KEYS.HelpArticlesInviteTip,
        related: [
          HelpArticleId.Receive,
          HelpArticleId.Join,
          HelpArticleId.Sync,
        ],
      },
      {
        id: HelpArticleId.Receive,
        title: I18N_KEYS.HelpArticlesReceiveTitle,
        intro: I18N_KEYS.HelpArticlesReceiveIntro,
        steps: [
          I18N_KEYS.HelpArticlesReceiveStep1,
          I18N_KEYS.HelpArticlesReceiveStep2,
          I18N_KEYS.HelpArticlesReceiveStep3,
        ],
        tip: I18N_KEYS.HelpArticlesReceiveTip,
        related: [
          HelpArticleId.Invite,
          HelpArticleId.Unlock,
          HelpArticleId.Join,
        ],
      },
      {
        id: HelpArticleId.Join,
        title: I18N_KEYS.HelpArticlesJoinTitle,
        intro: I18N_KEYS.HelpArticlesJoinIntro,
        steps: [
          I18N_KEYS.HelpArticlesJoinStep1,
          I18N_KEYS.HelpArticlesJoinStep2,
          I18N_KEYS.HelpArticlesJoinStep3,
        ],
        tip: I18N_KEYS.HelpArticlesJoinTip,
        related: [HelpArticleId.Receive, HelpArticleId.Switch],
      },
      {
        id: HelpArticleId.Conflicts,
        title: I18N_KEYS.HelpArticlesConflictsTitle,
        intro: I18N_KEYS.HelpArticlesConflictsIntro,
        steps: [
          I18N_KEYS.HelpArticlesConflictsStep1,
          I18N_KEYS.HelpArticlesConflictsStep2,
          I18N_KEYS.HelpArticlesConflictsStep3,
        ],
        tip: I18N_KEYS.HelpArticlesConflictsTip,
        related: [HelpArticleId.Sync, HelpArticleId.Recover],
      },
    ],
  },
  {
    id: HelpGroupId.Safety,
    title: I18N_KEYS.HelpGroupsSafety,
    articles: [
      {
        id: HelpArticleId.Recover,
        title: I18N_KEYS.HelpArticlesRecoverTitle,
        intro: I18N_KEYS.HelpArticlesRecoverIntro,
        steps: [
          I18N_KEYS.HelpArticlesRecoverStep1,
          I18N_KEYS.HelpArticlesRecoverStep2,
          I18N_KEYS.HelpArticlesRecoverStep3,
        ],
        tip: I18N_KEYS.HelpArticlesRecoverTip,
        related: [HelpArticleId.Lost, HelpArticleId.Unlock, HelpArticleId.Join],
      },
      {
        id: HelpArticleId.Lost,
        title: I18N_KEYS.HelpArticlesLostTitle,
        intro: I18N_KEYS.HelpArticlesLostIntro,
        steps: [
          I18N_KEYS.HelpArticlesLostStep1,
          I18N_KEYS.HelpArticlesLostStep2,
          I18N_KEYS.HelpArticlesLostStep3,
        ],
        tip: I18N_KEYS.HelpArticlesLostTip,
        related: [HelpArticleId.Recover, HelpArticleId.Privacy],
      },
      {
        id: HelpArticleId.Privacy,
        title: I18N_KEYS.HelpArticlesPrivacyTitle,
        intro: I18N_KEYS.HelpArticlesPrivacyIntro,
        steps: [
          I18N_KEYS.HelpArticlesPrivacyStep1,
          I18N_KEYS.HelpArticlesPrivacyStep2,
          I18N_KEYS.HelpArticlesPrivacyStep3,
        ],
        tip: I18N_KEYS.HelpArticlesPrivacyTip,
        related: [HelpArticleId.Technical, HelpArticleId.Export],
      },
      {
        id: HelpArticleId.Technical,
        title: I18N_KEYS.HelpArticlesTechnicalTitle,
        intro: I18N_KEYS.HelpArticlesTechnicalIntro,
        steps: [
          I18N_KEYS.HelpArticlesTechnicalStep1,
          I18N_KEYS.HelpArticlesTechnicalStep2,
          I18N_KEYS.HelpArticlesTechnicalStep3,
        ],
        tip: I18N_KEYS.HelpArticlesTechnicalTip,
        related: [HelpArticleId.HowItWorks, HelpArticleId.Privacy],
      },
    ],
  },
];

export function helpGroups({
  translate,
  sentinel,
}: HelpCatalogRequest): readonly HelpGroup[] {
  const excluded = new Set<HelpArticleId>(
    sentinel
      ? [HelpArticleId.Create, HelpArticleId.Extension]
      : [HelpArticleId.Sentinel],
  );
  return groups.map((group) => ({
    id: group.id,
    title: translate(group.title),
    articles: group.articles
      .filter((article) => !excluded.has(article.id))
      .map((article) => {
        const request: HelpVisualRequest = { id: article.id, translate };
        return {
          id: article.id,
          visual: helpVisual(request),
          title: translate(article.title),
          intro: translate(article.intro),
          steps: article.steps.map((step) => translate(step)),
          tip: translate(article.tip),
          related: article.related.filter((id) => !excluded.has(id)),
        };
      }),
  }));
}

function searchable(text: string): string {
  return text.normalize("NFKC").toLowerCase().replaceAll("ё", "е");
}

enum MatchRank {
  Body,
  TitleWords,
  TitlePhrase,
  TitlePrefix,
  ExactTitle,
}

/** Preserve reading order for equal matches, putting the best topic first. */
export function searchHelp({
  groups,
  query,
}: HelpSearchRequest): readonly HelpGroup[] {
  const phrase = searchable(query).trim().replace(/\s+/gu, " ");
  if (!phrase) return groups;
  const terms = phrase.split(" ");

  function rank(article: HelpArticle): MatchRank {
    const title = searchable(article.title);
    if (title === phrase) return MatchRank.ExactTitle;
    if (title.startsWith(phrase)) return MatchRank.TitlePrefix;
    if (title.includes(phrase)) return MatchRank.TitlePhrase;
    if (terms.every((term) => title.includes(term)))
      return MatchRank.TitleWords;
    return MatchRank.Body;
  }

  type RankedGroup = { group: HelpGroup; rank: MatchRank };
  const results: RankedGroup[] = [];
  for (const group of groups) {
    const matches = group.articles.filter((article) => {
      const content = searchable(
        [
          group.title,
          article.title,
          article.intro,
          ...article.steps,
          article.tip,
          ...visualText(article.visual),
        ].join(" "),
      );
      return terms.every((term) => content.includes(term));
    });
    matches.sort((...[a, b]) => rank(b) - rank(a));
    const first = matches[0];
    if (!first) continue;
    const result: RankedGroup = {
      group: { ...group, articles: matches },
      rank: rank(first),
    };
    results.push(result);
  }
  return results
    .sort((...[a, b]) => b.rank - a.rank)
    .map((result) => result.group);
}
