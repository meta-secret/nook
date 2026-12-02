import { expect, type Page } from '@playwright/test'
import fs from 'node:fs/promises'
import { LogLevel } from '../../../nook-web-shared/src/vault-app/lib/runtime/log-level'
import { UI_TIMEOUT_MS } from './environment'
import { waitForVaultAppMount } from './vault-runtime'
import { parseJson, readStringProperty, requireRecord } from './guards'

export type NookLogEntry = {
  ts: string
  level: string
  scope: string
  message: string
  data?: string
}

const APP_LOGS_SCHEMA = 'nook.app-logs.v1' as const
const APP_LOGS_ATTACHMENT_LIMIT = 5000
const APP_LOGS_FAILURE_PRINT_LIMIT = 500

function buildAppLogsUrl(options?: {
  minLevel?: string
  limit?: number
  offset?: number
}): string {
  const params = new URLSearchParams()
  if (options?.minLevel) params.set('minLevel', options.minLevel)
  if (options && 'limit' in options) params.set('limit', String(options.limit))
  if (options && 'offset' in options) {
    params.set('offset', String(options.offset))
  }
  const query = params.toString()
  return query ? `/app-logs?${query}` : '/app-logs'
}

function parseLogLevel(value?: string): LogLevel {
  const normalized = typeof value === 'string' ? value.trim().toLowerCase() : ''
  switch (normalized) {
    case LogLevel.Error:
      return LogLevel.Error
    case LogLevel.Warn:
      return LogLevel.Warn
    case LogLevel.Info:
      return LogLevel.Info
    case LogLevel.Debug:
      return LogLevel.Debug
    case LogLevel.Trace:
      return LogLevel.Trace
    default:
      return LogLevel.Trace
  }
}

type AppLogsResponse = {
  meta: {
    schema: typeof APP_LOGS_SCHEMA
    generatedAt: string
    activeLevel: string
    minLevel: string
    limit: number
    offset: number
    returned: number
    total: number
  }
  entries: NookLogEntry[]
}

type AppLogsJsonValue =
  | AppLogsResponse
  | AppLogsResponse['meta']
  | NookLogEntry
  | NookLogEntry[]
  | string
  | number

export /** Read persisted app log entries when the runtime hook is available. */
async function readNookLogEntries(
  page: Page,
  limit: number,
): Promise<NookLogEntry[]> {
  return page.evaluate<NookLogEntry[], { lim: number; minLevel: LogLevel }>(
    async ({ lim, minLevel }) => {
      const log = window.__nookLog
      if (!log) throw new Error('__nookLog is not available on the page')
      return log.dump({
        minLevel,
        limit: lim,
        offset: 0,
      })
    },
    { lim: limit, minLevel: LogLevel.Trace },
  )
}

export async function readNookLogSnapshot(
  page: Page,
  options?: { minLevel?: string; limit?: number; offset?: number },
): Promise<AppLogsResponse> {
  const query = {
    schema: APP_LOGS_SCHEMA,
    minLevel: parseLogLevel(options?.minLevel),
    limit: ((...[v = APP_LOGS_ATTACHMENT_LIMIT]) => v)(options?.limit),
    offset: ((v) => (v ? v : 0))(options?.offset),
  }
  return page.evaluate(async (opts) => {
    const log = window.__nookLog
    if (!log) throw new Error('__nookLog is not available on the page')
    await log.flush()
    const [total, entries] = await Promise.all([
      log.count(),
      log.dump({
        minLevel: opts.minLevel,
        limit: opts.limit,
        offset: opts.offset,
      }),
    ])
    return {
      meta: {
        schema: opts.schema,
        generatedAt: new Date().toISOString(),
        activeLevel: log.getLevel(),
        minLevel: opts.minLevel,
        limit: opts.limit,
        offset: opts.offset,
        returned: entries.length,
        total,
      },
      entries,
    }
  }, query)
}

export function printNookLogEntries(label: string, entries: NookLogEntry[]) {
  console.log(`[${label}] last ${entries.length} app log entries:`)
  for (const entry of entries) {
    const data = entry.data ? ` ${entry.data}` : ''
    console.log(
      `  ${entry.ts} ${entry.level.toUpperCase()} [${entry.scope}] ${entry.message}${data}`,
    )
  }
}

/**
 * Fetch persisted app logs via the `/app-logs` JSON export route.
 * Prefer this over ad-hoc `page.evaluate` when debugging e2e failures.
 */
export async function fetchAppLogs(
  page: Page,
  options?: {
    minLevel?: string
    limit?: number
    offset?: number
  },
): Promise<AppLogsResponse> {
  const url = buildAppLogsUrl(options)
  await page.goto(url)
  await waitForVaultAppMount(page)
  const json = page.getByTestId('app-logs-json')
  const error = page.getByTestId('app-logs-error')
  await expect(json.or(error)).toBeVisible({ timeout: UI_TIMEOUT_MS })
  await expect(error).toHaveCount(0)
  const text = await json.textContent()
  if (!text) {
    throw new Error('`/app-logs` returned an empty JSON body')
  }
  const payloadRecord = requireRecord(parseJson(text), 'app logs response')
  const metaRecord = requireRecord(payloadRecord.meta, 'app logs metadata')
  if (metaRecord.schema !== APP_LOGS_SCHEMA) {
    throw new Error(`Unexpected /app-logs schema: ${String(metaRecord.schema)}`)
  }
  const entriesValue = payloadRecord.entries
  if (!Array.isArray(entriesValue)) {
    throw new Error('Unexpected /app-logs entries payload')
  }
  const entries: NookLogEntry[] = []
  for (const entryValue of entriesValue) {
    const entry = requireRecord(entryValue, 'app log entry')
    const parsedEntry: NookLogEntry = {
      ts: readStringProperty(entry, 'ts', 'app log entry'),
      level: readStringProperty(entry, 'level', 'app log entry'),
      scope: readStringProperty(entry, 'scope', 'app log entry'),
      message: readStringProperty(entry, 'message', 'app log entry'),
    }
    if (Object.prototype.hasOwnProperty.call(entry, 'data')) {
      parsedEntry.data = readStringProperty(entry, 'data', 'app log entry')
    }
    entries.push(parsedEntry)
  }
  const readNumberProperty = (key: string): number => {
    const value = metaRecord[key]
    if (typeof value !== 'number') {
      throw new Error(`Unexpected app log metadata: ${key}`)
    }
    return value
  }
  const numericMetadata = {
    limit: readNumberProperty('limit'),
    offset: readNumberProperty('offset'),
    returned: readNumberProperty('returned'),
    total: readNumberProperty('total'),
  }
  return {
    meta: {
      schema: APP_LOGS_SCHEMA,
      generatedAt: readStringProperty(
        metaRecord,
        'generatedAt',
        'app logs metadata',
      ),
      activeLevel: readStringProperty(
        metaRecord,
        'activeLevel',
        'app logs metadata',
      ),
      minLevel: readStringProperty(metaRecord, 'minLevel', 'app logs metadata'),
      ...numericMetadata,
    },
    entries,
  }
}

/** Read persisted app log entries when the runtime hook is available. */
export async function readPersistedAppLogs(
  page: Page,
  limit = 500,
): Promise<NookLogEntry[]> {
  return readNookLogEntries(page, limit)
}

/** Drain the in-memory log queue into IndexedDB before reading `/logs` or `/app-logs`. */
export async function flushNookLogPersistQueue(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const log = (
      window as Window & { __nookLog?: { flush: () => Promise<void> } }
    ).__nookLog
    await log?.flush()
  })
}

/** Assert persisted logs exclude secrets, credentials, and vault encryption keys. */
export async function assertAppLogsDoNotLeak(
  page: Page,
  sensitiveValues: string[],
) {
  await flushNookLogPersistQueue(page)
  const entries = await readPersistedAppLogs(page, 1000)
  const serialized = JSON.stringify(entries)
  for (const value of sensitiveValues) {
    expect(serialized).not.toContain(value)
  }
  expect(serialized).not.toMatch(/(?:secrets_key|members_key)\s*[:=]/i)
}

export async function waitForPersistedAppLog(
  page: Page,
  filter: {
    scope?: string
    level?: string
    messageIncludes?: string
  },
  options?: { limit?: number; timeoutMs?: number },
): Promise<NookLogEntry> {
  enum LogSearchStateKind {
    Searching = 'searching',
    Matched = 'matched',
  }

  type LogSearchState =
    | { kind: LogSearchStateKind.Searching }
    | { kind: LogSearchStateKind.Matched; entry: NookLogEntry }
  let searchState: LogSearchState = { kind: LogSearchStateKind.Searching }
  await expect
    .poll(
      async () => {
        await flushNookLogPersistQueue(page)
        const entries = await readNookLogEntries(
          page,
          ((...[v = 500]) => v)(options?.limit),
        )
        const found = findAppLogEntry(entries, filter)
        searchState =
          found.kind === AppLogEntryLookupKind.Missing
            ? { kind: LogSearchStateKind.Searching }
            : { kind: LogSearchStateKind.Matched, entry: found.entry }
        return searchState.kind === LogSearchStateKind.Matched
      },
      { timeout: ((...[v = UI_TIMEOUT_MS * 2]) => v)(options?.timeoutMs) },
    )
    .toBe(true)
  const entries = await readNookLogEntries(
    page,
    ((...[v = 500]) => v)(options?.limit),
  )
  const found = findAppLogEntry(entries, filter)
  if (found.kind === AppLogEntryLookupKind.Missing) {
    throw new Error('persisted app log poll completed without a matching entry')
  }
  return found.entry
}

/** Wait for each persisted log milestone in order (see `nook-app/.cortex/docs/spec/logging.md`). */
export async function expectAppLogMilestones(
  page: Page,
  milestones: Array<{
    scope?: string
    level?: string
    messageIncludes: string
  }>,
  options?: { limit?: number; timeoutMs?: number },
): Promise<void> {
  let lastEntries: NookLogEntry[] = []
  await expect
    .poll(
      async () => {
        await flushNookLogPersistQueue(page)
        lastEntries = await readNookLogEntries(
          page,
          ((...[v = 500]) => v)(options?.limit),
        )
        return appLogMilestonesAreInOrder(lastEntries, milestones)
      },
      { timeout: ((...[v = UI_TIMEOUT_MS * 2]) => v)(options?.timeoutMs) },
    )
    .toBe(true)

  expect(
    appLogMilestonesAreInOrder(lastEntries, milestones),
    `expected app log milestones in order: ${JSON.stringify(milestones)}`,
  ).toBe(true)
}

export enum AppLogEntryLookupKind {
  Missing = 'missing',
  Found = 'found',
}

export type AppLogEntryLookup =
  | { kind: AppLogEntryLookupKind.Missing }
  | { kind: AppLogEntryLookupKind.Found; entry: NookLogEntry }

export function findAppLogEntry(
  entries: NookLogEntry[],
  filter: {
    scope?: string
    level?: string
    messageIncludes?: string
  },
): AppLogEntryLookup {
  const entry = entries.find((entry) => {
    if (filter.scope && entry.scope !== filter.scope) return false
    if (filter.level && entry.level !== filter.level) return false
    if (
      filter.messageIncludes &&
      !entry.message.includes(filter.messageIncludes)
    ) {
      return false
    }
    return true
  })
  return entry
    ? { kind: AppLogEntryLookupKind.Found, entry }
    : { kind: AppLogEntryLookupKind.Missing }
}

export function appLogEntryMatches(
  entry: NookLogEntry,
  filter: {
    scope?: string
    level?: string
    messageIncludes?: string
  },
): boolean {
  if (filter.scope && entry.scope !== filter.scope) return false
  if (filter.level && entry.level !== filter.level) return false
  if (
    filter.messageIncludes &&
    !entry.message.includes(filter.messageIncludes)
  ) {
    return false
  }
  return true
}

export function appLogMilestonesAreInOrder(
  entries: NookLogEntry[],
  milestones: Array<{
    scope?: string
    level?: string
    messageIncludes: string
  }>,
): boolean {
  let start = 0
  for (const milestone of milestones) {
    const index = entries.findIndex(
      (entry, offset) =>
        offset >= start && appLogEntryMatches(entry, milestone),
    )
    if (index === -1) return false
    start = index + 1
  }
  return true
}

export function expectAppLogEntry(
  entries: NookLogEntry[],
  filter: {
    scope?: string
    level?: string
    messageIncludes?: string
  },
): NookLogEntry {
  const lookup = findAppLogEntry(entries, filter)
  if (lookup.kind === AppLogEntryLookupKind.Missing) {
    throw new Error(
      `expected app log matching ${JSON.stringify(filter)}; got scopes: ${[
        ...new Set(entries.map((e) => e.scope)),
      ].join(', ')}`,
    )
  }
  return lookup.entry
}

export function parseLogsPageStoredCount(text: unknown): number {
  const match = typeof text === 'string' ? text.match(/(\d+) stored/) : false
  return match ? Number(match[1]) : 0
}

/** Wait until `/logs` shows a stored count matching `predicate` (WASM may init late). */
export async function waitForLogsPageStoredCount(
  page: Page,
  predicate: (count: number) => boolean,
  options?: { timeoutMs?: number },
): Promise<number> {
  let count = 0
  await expect
    .poll(
      async () => {
        await page.getByTestId('logs-refresh-btn').click()
        count = parseLogsPageStoredCount(
          await page.getByTestId('logs-count').textContent(),
        )
        return predicate(count)
      },
      { timeout: ((...[v = UI_TIMEOUT_MS * 2]) => v)(options?.timeoutMs) },
    )
    .toBe(true)
  return count
}

export async function expectLogsPageHasEntries(page: Page): Promise<void> {
  await waitForVaultAppMount(page)
  await expect(page.getByTestId('logs-page')).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
  await waitForLogsPageStoredCount(page, (stored) => stored > 0)
  await expect(page.getByTestId('logs-entry').first()).toBeVisible({
    timeout: UI_TIMEOUT_MS,
  })
}

/**
 * Print the app's persisted IndexedDB debug log (`window.__nookLog`) to the
 * test output. The WASM logger persists everything at or above the active
 * level, so lower the level (e.g. `VITE_LOG_LEVEL=debug`) to capture more.
 */
export async function dumpNookLogs(
  page: Page,
  label = 'nook-logs',
  options?: { limit?: number },
) {
  try {
    const entries = await readNookLogEntries(
      page,
      ((...[v = 200]) => v)(options?.limit),
    )
    printNookLogEntries(label, entries)
  } catch (error) {
    console.warn(
      `[${label}] failed to dump app logs:`,
      error instanceof Error ? error.message : error,
    )
  }
}

/**
 * Attach a canonical `/app-logs`-style JSON payload to a Playwright test result.
 * Prints the same entries only when requested by the caller. Wired globally via
 * the {@link file://./fixtures.ts} auto fixture — no per-spec `afterEach` needed.
 * Never throws.
 */
export async function attachNookLogsForTest(
  page: Page,
  testInfo: import('@playwright/test').TestInfo,
  options?: {
    attachmentName?: string
    print?: boolean
  },
) {
  try {
    const payload = await readNookLogSnapshot(page, {
      minLevel: 'trace',
      limit: APP_LOGS_ATTACHMENT_LIMIT,
      offset: 0,
    })
    if (options?.print && payload.entries.length > 0) {
      printNookLogEntries(
        `nook-logs] [${testInfo.title}`,
        payload.entries.slice(-APP_LOGS_FAILURE_PRINT_LIMIT),
      )
    }
    const body = JSON.stringify(
      payload,
      (_key: string, value: AppLogsJsonValue): AppLogsJsonValue => value,
      2,
    )
    const attachmentName =
      options && options.attachmentName
        ? options.attachmentName
        : NookAppLogAttachmentName.Primary
    const attachmentPath = testInfo.outputPath(attachmentName)
    await fs.writeFile(attachmentPath, body)
    await testInfo.attach(attachmentName, {
      path: attachmentPath,
      contentType: 'application/json',
    })
  } catch {
    // Post-mortem logging must never fail the run.
  }
}

export enum NookAppLogAttachmentName {
  Primary = 'nook-app-logs.json',
  SentinelInitiator = 'sentinel-initiator-nook-app-logs.json',
}
