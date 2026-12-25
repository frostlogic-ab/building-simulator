import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { builtProgram } from '../../src/main/core-process'
import { freeFolder, nameOfCopy, templatesIn } from '../../src/main/templates'
import { cardsOf, rowsOf } from '../../src/renderer/ui/start/cards'
import { chosenIn, defaultsOf, problemWith, timesIn } from '../../src/renderer/ui/start/options'
import type { Choice, RecentBuilding, Template } from '../../src/shared/start-api'

const root = join(import.meta.dirname, '../../..')
const core = builtProgram(root, 'bsim-core')
const cottage = join(import.meta.dirname, '../fixtures/templates/cottage')

let folder: string
beforeAll(() => {
  folder = mkdtempSync(join(tmpdir(), 'start-'))
  // The templates of the person who runs this are not a part of the test.
  vi.stubEnv('BSIM_USER_FOLDER', join(folder, 'user'))
  cpSync(join(root, 'templates'), join(folder, 'templates'), { recursive: true })
})
afterAll(() => {
  vi.unstubAllEnvs()
  rmSync(folder, { recursive: true, force: true })
})

const choiceOf = (templates: Template[], more: Partial<Choice> = {}): Choice => ({
  templates,
  problems: [],
  recent: [],
  open: null,
  copiesIn: 'C:/buildings',
  ...more,
})

describe('the templates on the start page', () => {
  it('have the picture and the text of each folder, also of one that is added', async () => {
    const templates = join(folder, 'templates')
    const before = cardsOf(choiceOf((await templatesIn(core, templates)).templates), false)
    expect(before.length).toBeGreaterThan(0)
    for (const { name, text, picture } of before) {
      expect(name).not.toBe('')
      expect(text).not.toBe('')
      expect(picture).toMatch(/^data:image\/jpeg;base64,.{100}/)
    }

    cpSync(cottage, join(templates, 'cottage'), { recursive: true })
    const found = await templatesIn(core, templates)
    expect(found.problems).toEqual([])
    const after = cardsOf(choiceOf(found.templates), false)
    expect(after).toHaveLength(before.length + 1)
    const picture = readFileSync(join(cottage, 'picture.png')).toString('base64')
    expect(after.find(({ name }) => name === 'Cottage')).toMatchObject({
      text: 'A small house by a lake',
      picture: `data:image/png;base64,${picture}`,
      isOpen: false,
    })
    const names = found.templates.find(({ id }) => id === 'cottage')?.options.map((it) => it.name)
    expect(names).toEqual(['Name on the door', 'Roof'])
  })

  it('are apart from those of the user, and say what is wrong with others', async () => {
    const own = join(folder, 'user/templates')
    cpSync(cottage, join(own, 'mine'), { recursive: true })
    mkdirSync(join(own, 'broken'))
    writeFileSync(join(own, 'broken/template.json'), '{')
    const { templates, problems } = await templatesIn(core, join(root, 'templates'))
    expect(cardsOf(choiceOf(templates), true).map((it) => it.template.id)).toEqual(['mine'])
    expect(cardsOf(choiceOf(templates), false).map((it) => it.template.id)).not.toContain('mine')
    expect(problems.join()).toContain('broken/template.json')
  })

  it('say why when there is no core to ask', async () => {
    await expect(templatesIn('no-such-core', folder)).rejects.toThrow('no-such-core is missing')
  })
})

const template: Template = {
  id: 'house',
  name: 'House',
  description: null,
  version: 1,
  picture: 'data:image/png;base64,AAAA',
  is_own: false,
  options: [
    { id: 'title', name: 'Title', description: null, kind: { type: 'text', default: 'Home' } },
    {
      id: 'open',
      name: 'Open',
      description: null,
      kind: {
        type: 'hours',
        default: { start: '07:15', end: '19:00' },
        within: { start: '05:00', end: '23:00' },
      },
    },
    {
      id: 'crowd',
      name: 'Crowd',
      description: null,
      kind: { type: 'people', default: 18, min: 3, max: 60 },
    },
  ],
}
const recent = (more: Partial<RecentBuilding>): RecentBuilding => ({
  folder: 'C:/buildings/Home',
  folderName: 'Home',
  name: 'Home',
  place: 'Kiruna',
  template: 'house',
  openedAt: new Date(2026, 11, 23, 23, 50).toISOString(),
  leftAt: '2026-01-12T14:30:00.500',
  ...more,
})

describe('the marks and the recent buildings', () => {
  it('mark the template and the building that are open', () => {
    const other = recent({ folder: 'C:/buildings/Home 2', folderName: 'Home 2' })
    const open = { folder: other.folder, template: other.template }
    const choice = choiceOf([template], { recent: [recent({}), other], open })
    expect(cardsOf(choice, false).map((it) => it.isOpen)).toEqual([true])
    expect(rowsOf(choice, new Date()).map((it) => it.isOpen)).toEqual([false, true])
    expect(rowsOf(choice, new Date())[1]?.text).toBe('Home 2 · Kiruna')
  })

  it('tell copies with one name apart, and where and when each goes on', () => {
    const all = [
      recent({}),
      recent({ folderName: 'Home 2', leftAt: null }),
      recent({ template: 'gone', place: null, openedAt: new Date(2026, 11, 20).toISOString() }),
    ]
    const now = new Date(2026, 11, 24, 0, 5)
    const rows = rowsOf(choiceOf([template], { recent: all }), now)
    expect(rows.map(({ text, when, picture }) => [text, when, picture])).toEqual([
      ['Kiruna · goes on at 14:30, 12 Jan', 'Yesterday', template.picture],
      ['Home 2 · Kiruna · from its start', 'Yesterday', template.picture],
      ['goes on at 14:30, 12 Jan', '4 days ago', null],
    ])
  })
})

describe('the options', () => {
  const { options } = template
  const kindOf = (id: string) => {
    const kind = options.find((it) => it.id === id)?.kind
    if (!kind) throw new Error(`There is no ${id}`)
    return kind
  }

  it('need no answer, and only tell what was changed', () => {
    const values = defaultsOf(options)
    expect(options.map(({ id, kind }) => problemWith(kind, values[id] ?? ''))).toEqual(['', '', ''])
    expect(chosenIn(options, values)).toEqual({})
    const hours = { start: '07:15', end: '19:00' }
    expect(chosenIn(options, { ...values, crowd: 25, open: hours })).toEqual({ crowd: 25 })
  })

  it('say what cannot be chosen', () => {
    expect(problemWith(kindOf('title'), ' ')).not.toBe('')
    expect(problemWith(kindOf('crowd'), 61)).toBe('From 3 to 60.')
    expect(problemWith(kindOf('crowd'), NaN)).toBe('From 3 to 60.')
    expect(problemWith(kindOf('open'), { start: '19:00', end: '07:15' })).not.toBe('')
  })

  it('have every half hour, and the default when it is another time', () => {
    const times = timesIn({ start: '05:00', end: '07:00' }, { start: '05:15', end: '07:00' })
    expect(times).toEqual(['05:00', '05:15', '05:30', '06:00', '06:30', '07:00'])
  })

  it('name the folder of the copy, and never use one that is there', () => {
    expect(nameOfCopy(template, {})).toBe('Home')
    expect(nameOfCopy(template, { title: 'Villa' })).toBe('Villa')
    expect(nameOfCopy({ ...template, options: [] }, {})).toBe('House')
    mkdirSync(join(folder, 'Home'))
    expect(freeFolder(folder, 'Home')).toBe(join(folder, 'Home 2'))
    expect(freeFolder(folder, 'Villa')).toBe(join(folder, 'Villa'))
  })
})
