import { assert, describe, expect, test } from 'vitest'
import { fireEvent, render } from '@testing-library/svelte'
import { requireInputElement } from '../test-dom-helpers'
import FormControlsFixture from './FormControlsFixture.svelte'

describe('shared native form controls', () => {
  test('label activation updates bindings and form submission together', async () => {
    const view = render(FormControlsFixture)
    const form = view.getByRole('form')
    assert.instanceOf(form, HTMLFormElement)
    const title = requireInputElement(view.getByLabelText('Title'))
    expect(title.value).toBe('start')
    expect(title.required).toBe(true)
    expect(title.classList.contains('h-10')).toBe(false)
    expect(title.classList.contains('h-11')).toBe(true)
    await fireEvent.input(title, { target: { value: 'changed' } })
    await fireEvent.input(view.getByLabelText('Notes'), {
      target: { value: 'memo' },
    })
    expect(new FormData(form).has('enabled')).toBe(false)
    await fireEvent.click(view.getByText('Enabled'))
    expect(view.getByRole('status').textContent).toBe('changed/memo/true/1')
    expect(Array.from(new FormData(form).entries())).toEqual([
      ['title', 'changed'],
      ['notes', 'memo'],
      ['enabled', 'yes'],
    ])
  })

  test('forwards events and refs while the browser owns the secret and file inputs', async () => {
    const view = render(FormControlsFixture)
    const secret = requireInputElement(view.getByLabelText('Secret'))
    const action = view.getByRole('button', {
      name: 'Focus',
    })
    assert.instanceOf(action, HTMLButtonElement)
    expect(action.type).toBe('button')
    expect(action.className).toBe('custom')
    expect(secret.autocomplete).toBe('new-password')
    await fireEvent.input(secret, { target: { value: 'temporary' } })
    expect(document.activeElement).toBe(action)
    secret.value = ''
    await fireEvent.click(view.getByRole('checkbox'))
    expect(secret.disabled).toBe(true)
    expect(secret.value).toBe('')
    await fireEvent.click(action)
    expect(document.activeElement).toBe(view.getByLabelText('Title'))
    const files = requireInputElement(view.getByLabelText('Files'))
    expect(files.type).toBe('file')
    expect(files.multiple).toBe(true)
  })

  test('preserves default button styling and isolated icon layout', async () => {
    const view = render(FormControlsFixture)
    const submit = view.getByRole('button', {
      name: 'Submit',
    })
    assert.instanceOf(submit, HTMLButtonElement)
    expect(submit.type).toBe('submit')
    expect(submit.classList.contains('nk-steel')).toBe(true)
    expect(submit.classList.contains('h-10')).toBe(true)
    const toggle = view.getByRole('button', { name: 'Toggle' })
    expect(toggle.className).toBe('nk-icon-btn')
    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-pressed')).toBe('true')
  })
})
