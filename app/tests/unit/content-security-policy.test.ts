import { describe, expect, it } from 'vitest'
import { contentSecurityPolicy } from '../../src/content-security-policy'

describe('contentSecurityPolicy', () => {
  it('allows only the files of the app in the built page', () => {
    const policy = contentSecurityPolicy('production')
    expect(policy).toContain("default-src 'self'")
    expect(policy).not.toMatch(/unsafe|https?:|ws:|\*/)
  })

  it('never allows inline scripts or eval, also not in development', () => {
    const scripts = contentSecurityPolicy('development')
      .split('; ')
      .filter((directive) => directive.startsWith('script-src'))
    expect(scripts).toEqual(["script-src 'self'"])
  })
})
