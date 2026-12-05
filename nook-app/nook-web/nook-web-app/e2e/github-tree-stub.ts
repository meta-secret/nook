/** Pin a copy only when a reader observes HEAD. Later writes cannot change it. */
export class GithubTreeStub {
  private revision = 0
  private readonly snapshots = new Map<string, string[]>()

  changed() {
    this.revision++
  }

  get hasCommits() {
    return this.revision > 0
  }

  head(files: ReadonlyMap<string, string>) {
    const sha = (this.revision + 1).toString(16).padStart(40, '0')
    if (!this.snapshots.has(sha)) this.snapshots.set(sha, [...files.keys()])
    return sha
  }

  read(sha: string) {
    const paths = this.snapshots.get(sha)
    if (!paths) return { status: 404, body: '{}' }
    return {
      json: {
        sha,
        tree: paths.map((path) => ({ path, type: 'blob' })),
        truncated: false,
      },
    }
  }
}
