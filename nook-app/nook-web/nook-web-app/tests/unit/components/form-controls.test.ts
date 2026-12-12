import { assert, describe, expect, test } from 'vitest'
import { fireEvent, render } from '@testing-library/svelte'
import { requireInputElement } from '../test-dom-helpers'
import FormControlsFixture from './FormControlsFixture.svelte'

interface FieldEdit {
  readonly target: { readonly value: string }
}
interface ButtonName {
  readonly name: string
}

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
    const titleEdit: FieldEdit = { target: { value: 'changed' } }
    const notesEdit: FieldEdit = { target: { value: 'memo' } }
    await fireEvent.input(title, titleEdit)
    await fireEvent.input(view.getByLabelText('Notes'), notesEdit)
    expect(new FormData(form).has('enabled')).toBe(false)
    await fireEvent.click(view.getByText('Enabled'))
    expect(view.getByRole('status').textContent).toBe('changed/memo/true/1')
    const expectedFields: [string, string][] = [
      ['title', 'changed'],
      ['notes', 'memo'],
      ['enabled', 'yes'],
    ]
    expect(Array.from(new FormData(form).entries())).toEqual(expectedFields)
  })

  test('forwards events and refs while the browser owns the secret and file inputs', async () => {
    const view = render(FormControlsFixture)
    const secret = requireInputElement(view.getByLabelText('Secret'))
    const actionName: ButtonName = { name: 'Focus' }
    const action = view.getByRole('button', actionName)
    assert.instanceOf(action, HTMLButtonElement)
    expect(action.type).toBe('button')
    expect(action.className).toBe('custom')
    expect(secret.autocomplete).toBe('new-password')
    const edit: FieldEdit = { target: { value: 'temporary' } }
    await fireEvent.input(secret, edit)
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
    const submitName: ButtonName = { name: 'Submit' }
    const submit = view.getByRole('button', submitName)
    assert.instanceOf(submit, HTMLButtonElement)
    expect(submit.type).toBe('submit')
    expect(submit.classList.contains('nk-steel')).toBe(true)
    expect(submit.classList.contains('h-10')).toBe(true)
    const toggleName: ButtonName = { name: 'Toggle' }
    const toggle = view.getByRole('button', toggleName)
    expect(toggle.className).toBe('nk-icon-btn')
    await fireEvent.click(toggle)
    expect(toggle.getAttribute('aria-pressed')).toBe('true')
  })
})
