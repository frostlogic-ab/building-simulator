import type { BuildingsApi } from '../../../shared/start-api'
import type { Store } from '../../state/store'
import { html, setText } from '../dom'
import { LONGEST_TEXT } from './options'

/**
 * Asks what to call the template that the building is saved as. `name` is the one the building was
 * opened with, for when it does not run yet. `say` tells what came of it.
 */
export function createSaveAsTemplate(
  buildings: BuildingsApi,
  store: Store,
  name: string,
  say: (text: string) => void,
): HTMLDialogElement {
  const input = html('input', {
    type: 'text',
    id: 'template-name',
    maxlength: String(LONGEST_TEXT),
    'aria-describedby': 'template-problem',
  })
  const problem = html('p', { class: 'note', id: 'template-problem', role: 'alert', hidden: '' })
  const cancel = html('button', { type: 'button', class: 'side-action' }, 'Cancel')
  const save = html('button', { type: 'submit', class: 'main-action' }, 'Save template')
  const form = html(
    'form',
    {},
    html('label', { for: input.id }, 'Name'),
    input,
    problem,
    html('div', { class: 'buttons' }, cancel, save),
  )
  form.noValidate = true
  const dialog = html(
    'dialog',
    { class: 'permission name-template', 'aria-labelledby': 'template-title' },
    html('h2', { id: 'template-title' }, 'Save this building as a template'),
    html(
      'p',
      { class: 'muted' },
      'It is then on the start page. Each copy of it goes on from how the building is now.',
    ),
    form,
  )
  const showProblem = (text: string) => {
    setText(problem, text)
    problem.hidden = text === ''
  }
  const check = () => {
    save.disabled = input.value.trim() === ''
  }

  input.addEventListener('input', check)
  cancel.addEventListener('click', () => {
    dialog.close()
  })
  form.addEventListener('submit', (event) => {
    event.preventDefault()
    const chosen = input.value.trim()
    if (!chosen || save.disabled) return
    save.disabled = true
    void buildings.saveAsTemplate(chosen).then((reason) => {
      check()
      if (reason !== null) {
        showProblem(`It was not saved. ${reason}`)
        return
      }
      dialog.close()
      say(`“${chosen}” is one of your templates now.`)
    })
  })
  buildings.onSaveAsTemplate(() => {
    if (dialog.open) return
    input.value = store.live?.model.name ?? name
    showProblem('')
    check()
    dialog.showModal()
    input.select()
  })
  return dialog
}
