import { screen } from '@testing-library/svelte'
import { expect } from 'vitest'

/** Each setup route owns one visible product heading before its diagram.
 * Stage announcements must not duplicate it, even in nested panels. */
export function expectDiagramTitle(diagram: HTMLElement, title: string) {
  const heading = screen.getByRole('heading', { level: 1 })
  expect(screen.getByText(title, { exact: true })).toBe(heading)
  expect(heading.matches('.welcome-title-row > .welcome-title')).toBe(true)
  expect(heading.closest('.sr-only, [hidden]')).toBeFalsy()
  expect(
    heading.compareDocumentPosition(diagram) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy()
  return heading
}
