import { createHash } from 'node:crypto'
import { Option, Schema } from 'effect'

const readCommit = Schema.decodeUnknownOption(
  Schema.Struct({
    variables: Schema.Struct({
      input: Schema.Struct({
        branch: Schema.Struct({
          repositoryNameWithOwner: Schema.String,
          branchName: Schema.String,
        }),
        expectedHeadOid: Schema.String,
        fileChanges: Schema.Struct({
          additions: Schema.Array(
            Schema.Struct({ path: Schema.String, contents: Schema.String }),
          ),
        }),
        message: Schema.Struct({ headline: Schema.String }),
      }),
    }),
  }),
)

export function githubCommitRepository(body: unknown) {
  const parsed = readCommit(body)
  return Option.isSome(parsed)
    ? parsed.value.variables.input.branch.repositoryNameWithOwner
    : ''
}

export function githubBlobSha(content: string) {
  return createHash('sha1')
    .update('blob ' + Buffer.byteLength(content) + '\0')
    .update(content)
    .digest('hex')
}

type GitSnapshot = {
  revision: number
  files: ReadonlyMap<string, string>
  sha: string
  commit: { tree: { sha: string } }
}

enum FileStatus {
  Added = 'added',
  Removed = 'removed',
  Modified = 'modified',
}

/** An immutable tree and linear commit chain shared by every browser reading this repo. */
export class GithubTreeStub {
  private revision = 0
  private readonly blobs = new Map<string, string>()
  private readonly snapshots = new Map<string, GitSnapshot>()
  private readonly commits = new Map<string, GitSnapshot>()

  changed(files?: ReadonlyMap<string, string>) {
    this.revision++
    if (files) this.head(files)
  }

  get hasCommits() {
    return this.revision > 0
  }

  private current(files: ReadonlyMap<string, string>) {
    const sha = (this.revision * 2 + 1).toString(16).padStart(40, '0')
    const existing = this.commits.get(sha)
    if (existing) return existing
    const tree = (this.revision * 2 + 2).toString(16).padStart(40, '0')
    const snapshot: GitSnapshot = {
      revision: this.revision,
      files: new Map(files),
      sha,
      commit: { tree: { sha: tree } },
    }
    for (const value of files.values())
      this.blobs.set(githubBlobSha(value), value)
    this.commits.set(sha, snapshot)
    this.snapshots.set(tree, snapshot)
    return snapshot
  }

  head(files: ReadonlyMap<string, string>) {
    return this.current(files).commit.tree.sha
  }

  latest(files: ReadonlyMap<string, string>) {
    const { sha, commit } = this.current(files)
    return { sha, commit }
  }

  content(ref: string, path: string) {
    return this.commits.get(ref)?.files.get(path)
  }

  blob(sha: string) {
    const value = this.blobs.get(sha)
    if (typeof value !== 'string') return { status: 404, body: '{}' }
    return {
      json: {
        sha,
        encoding: 'base64',
        content: Buffer.from(value).toString('base64'),
      },
    }
  }

  read(sha: string) {
    const snapshot = this.snapshots.get(sha)
    if (!snapshot) return { status: 404, body: '{}' }
    return {
      json: {
        sha,
        tree: [...snapshot.files].map(([path, content]) => ({
          path,
          type: 'blob',
          mode: '100644',
          sha: githubBlobSha(content),
        })),
        truncated: false,
      },
    }
  }

  compare(range: string) {
    const [from = '', to = ''] = range.split('...')
    const base = this.commits.get(from)
    const tip = this.commits.get(to)
    if (!base || !tip || base.revision > tip.revision)
      return { status: 404, body: '{}' }
    const commits = [...this.commits.values()]
      .filter(
        ({ revision }) => revision > base.revision && revision <= tip.revision,
      )
      .map(({ sha }) => ({ sha }))
    const files = []
    for (const filename of new Set([
      ...base.files.keys(),
      ...tip.files.keys(),
    ])) {
      const old = base.files.get(filename)
      const next = tip.files.get(filename)
      if (old === next) continue
      if (typeof next === 'string')
        files.push({
          filename,
          status:
            typeof old === 'string' ? FileStatus.Modified : FileStatus.Added,
          sha: githubBlobSha(next),
        })
      else if (typeof old === 'string')
        files.push({
          filename,
          status: FileStatus.Removed,
          sha: githubBlobSha(old),
        })
    }
    return {
      json: {
        status: commits.length ? 'ahead' : 'identical',
        ahead_by: commits.length,
        behind_by: 0,
        total_commits: commits.length,
        base_commit: { sha: from },
        merge_base_commit: { sha: from },
        commits: commits.slice(-250),
        files: files.slice(0, 300),
      },
    }
  }

  publish(repo: string, files: Map<string, string>, body: unknown) {
    const parsed = readCommit(body)
    if (Option.isNone(parsed)) return { status: 400, body: '{}' }
    const { branch, expectedHeadOid, fileChanges } =
      parsed.value.variables.input
    if (branch.repositoryNameWithOwner !== repo || branch.branchName !== 'main')
      return { status: 404, body: '{}' }
    const additions = fileChanges.additions
    if (
      !this.hasCommits ||
      expectedHeadOid !== this.current(files).sha ||
      !additions.length ||
      new Set(additions.map(({ path }) => path)).size !== additions.length ||
      additions.some(({ path }) => !path.startsWith('meta-secret-nook/'))
    )
      return { json: { data: {}, errors: [{ type: 'UNPROCESSABLE' }] } }
    for (const { path, contents } of additions)
      files.set(path, Buffer.from(contents, 'base64').toString('utf8'))
    this.changed(files)
    const { sha, commit } = this.current(files)
    return {
      json: {
        data: {
          createCommitOnBranch: {
            commit: { oid: sha, tree: { oid: commit.tree.sha } },
          },
        },
      },
    }
  }
}
