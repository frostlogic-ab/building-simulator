import type { Choice, RecentBuilding, Template } from '../../../shared/start-api'

/** A template as the page shows it. */
export interface Card {
  readonly template: Template
  readonly name: string
  readonly text: string
  /** An address to load the picture from. */
  readonly picture: string | null
  /** Whether the building that is open was made from it. */
  readonly isOpen: boolean
}

/** A building that was open before, as the page shows it. */
export interface Row {
  readonly folder: string
  readonly name: string
  readonly text: string
  /** When it was opened last. */
  readonly when: string
  readonly picture: string | null
  readonly isOpen: boolean
}

/** Those that come with the app, or the user's own. */
export function cardsOf({ templates, open }: Choice, isOwn: boolean): Card[] {
  return templates
    .filter((it) => it.is_own === isOwn)
    .map((template) => ({
      template,
      name: template.name,
      text: template.description ?? '',
      picture: template.picture,
      isOpen: template.id === open?.template,
    }))
}

export function rowsOf({ recent, templates, open }: Choice, now: Date): Row[] {
  return recent.map((it) => ({
    folder: it.folder,
    name: it.name,
    text: whereItIs(it, it.folder === open?.folder),
    when: daysAgo(new Date(it.openedAt), now),
    picture: templates.find(({ id }) => id === it.template)?.picture ?? null,
    isOpen: it.folder === open?.folder,
  }))
}

function whereItIs({ name, folderName, place, leftAt }: RecentBuilding, isOpen: boolean): string {
  return [
    // Two copies can have the same name.
    ...(folderName === name ? [] : [folderName]),
    ...(place ? [place] : []),
    ...(isOpen ? [] : [leftAt === null ? 'from its start' : `goes on at ${momentInWords(leftAt)}`]),
  ].join(' · ')
}

/** A simulated time such as `2026-01-12T14:30:00`, which has no time zone. */
function momentInWords(time: string): string {
  const [, day, month] = new Date(`${time.slice(0, 19)}Z`).toUTCString().split(/,? /)
  return `${time.slice(11, 16)}, ${String(Number(day))} ${month ?? ''}`
}

function daysAgo(then: Date, now: Date): string {
  const dayOf = (it: Date) => new Date(it.getFullYear(), it.getMonth(), it.getDate()).getTime()
  // Rounded, because a day can have 23 or 25 hours.
  const days = Math.round((dayOf(now) - dayOf(then)) / (24 * 3600 * 1000))
  if (!(days > 0)) return 'Today'
  return days === 1 ? 'Yesterday' : `${String(days)} days ago`
}
