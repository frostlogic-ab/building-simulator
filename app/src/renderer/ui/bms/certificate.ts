import type { Certificate } from '../../../shared/bms-api'
import { html, setText } from '../dom'
import type { BmsFeed } from './feed'
import { certificateInWords } from './words'

export interface Question {
  readonly element: HTMLElement
  /** Asks about this certificate, or nothing at all without one. */
  readonly show: (certificate: Certificate | undefined) => void
}

/**
 * Asks whether the certificate of an OPC UA device is right. `trusted` is called when the user has
 * said yes. Without an answer, the BMS does not speak with the device.
 */
export function createQuestion(feed: BmsFeed, trusted?: () => void): Question {
  const values = html('dl')
  const button = html('button', { type: 'button', class: 'main-action' }, 'Trust this certificate')
  const problem = html('small', { role: 'alert' })
  const element = html(
    'section',
    { class: 'certificate', 'aria-label': 'Certificate of the device' },
    html('b', {}, 'Is this the certificate of the device?'),
    html(
      'p',
      { class: 'muted' },
      'It proves which device this is. Compare it with what the device or its maker shows. The BMS asks only once.',
    ),
    values,
    button,
    problem,
  )
  element.hidden = true
  let shown: Certificate | undefined

  button.addEventListener('click', () => {
    if (!shown) return
    const { fingerprint } = shown
    button.disabled = true
    setText(problem, '')
    void feed.send({ type: 'trust-certificate', fingerprint }).then((answer) => {
      if (answer.accepted) {
        trusted?.()
        return
      }
      button.disabled = false
      setText(problem, `The certificate is not trusted: ${answer.reason}.`)
    })
  })
  return {
    element,
    show: (certificate) => {
      element.hidden = certificate === undefined
      if (certificate?.fingerprint === shown?.fingerprint) return
      shown = certificate
      button.disabled = false
      setText(problem, '')
      const lines = certificate ? certificateInWords(certificate) : []
      values.replaceChildren(
        ...lines.map(({ name, value }) =>
          html('div', {}, html('dt', {}, name), html('dd', {}, value)),
        ),
      )
    },
  }
}
