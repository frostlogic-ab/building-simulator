// The app takes the numbers from this file when it is built, so they are those of the engine.
import published from '../../../../../validation/deviations.md?raw'
import { DEVIATIONS } from '../../../shared/links'
import { html } from '../dom'

/** The largest difference in a row of the table on refrigeration, such as `8.2%`. */
function largest(what: string, deviations: string): string {
  const [, table = ''] = deviations.split('\n## Refrigeration against published data')
  const row = table.split('\n').find((line) => line.startsWith(`| ${what} |`))
  const number = row?.split('|')[2]?.trim()
  if (!number || !/^\d+(\.\d+)?%$/.test(number)) {
    throw new Error(`validation/deviations.md does not say how far off this is: ${what}`)
  }
  return number
}

/** How far the refrigeration is from real machines, with the numbers in `validation/deviations.md`. */
export const accuracyInWords = (deviations = published): string =>
  [
    'Refrigeration is the least accurate part of the simulation.',
    `Compared with published data of real machines, a chiller is up to ${largest('Chiller, electricity', deviations)} off in its electricity and ${largest('Chiller, cooling', deviations)} in its cooling.`,
    `A coil with frost is up to ${largest('Frosted coil, heat', deviations)} off in its heat.`,
    'Defrost is not validated.',
  ].join(' ')

/** From the 3D design: who learns from this must know how far to trust it. */
export const createAccuracyNote = (): HTMLElement =>
  html(
    'p',
    { class: 'muted accuracy' },
    `${accuracyInWords()} `,
    html(
      'a',
      { href: DEVIATIONS, target: '_blank', rel: 'noreferrer' },
      'See the published deviations',
    ),
  )
