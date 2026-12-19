/** English-only counts for the research sketch: "1 vault", "3 vaults". */
export function vaultCount(count: number): string {
  return count === 1 ? '1 vault' : `${count} vaults`
}

export function secretCount(count: number): string {
  return count === 1 ? '1 secret' : `${count} secrets`
}
