import { describe, expect, it } from 'vitest'
import { contentSecurityPolicy } from '../../src/content-security-policy'

describe('contentSecurityPolicy', () => {
  it('allows only the files of the app and WebSockets on this computer in the built page', () => {
    const policy = contentSecurityPolicy('production')
    expect(policy).toContain("default-src 'self'")
    expect(policy).toContain("connect-src 'self' ws://127.0.0.1:*;")
    expect(policy.replace('ws://127.0.0.1:*', '')).not.toMatch(/unsafe|https?:|wss?:|\*/)
  })

  it('never allows inline scripts or eval, also not in development', () => {
    const scripts = contentSecurityPolicy('development')
      .split('; ')
      .filter((directive) => directive.startsWith('script-src'))
    expect(scripts).toEqual(["script-src 'self'"])
  })
})
