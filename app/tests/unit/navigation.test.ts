import { describe, expect, it } from 'vitest'
import { isAppPage, isPublished } from '../../src/main/navigation'
import { DEVIATIONS } from '../../src/shared/links'

describe.each([
  ['the built page', 'file:///C:/app/out/renderer/index.html'],
  ['the dev server', 'http://127.0.0.1:5173/'],
])('with %s', (_name, appPage) => {
  it.each([appPage, `${appPage}#room`, `${appPage}?view=system`])('allows %s', (target) => {
    expect(isAppPage(target, appPage)).toBe(true)
  })

  it.each([
    'https://example.com/',
    'file:///C:/Windows/win.ini',
    'file://server/app/out/renderer/index.html',
    'http://127.0.0.1:5174/',
    'https://127.0.0.1:5173/',
    'http://127.0.0.1:5173@example.com/',
    'javascript:alert(1)',
    'about:blank',
    'not a url',
    '',
  ])('refuses %j', (target) => {
    expect(isAppPage(target, appPage)).toBe(false)
  })
})

it('opens nothing in the browser but the pages that are published', () => {
  expect(isPublished(DEVIATIONS)).toBe(true)
  for (const other of [
    'https://example.com/',
    'file:///C:/Windows/win.ini',
    `${DEVIATIONS}?a=b`,
    DEVIATIONS.replace('github.com', 'github.com.example.com'),
    '',
  ]) {
    expect(isPublished(other), other).toBe(false)
  }
})
