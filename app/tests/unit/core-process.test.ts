import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CoreProcess } from '../../src/main/core-process'

// `node serve <options>` stands in for the core: it looks for a program named "serve".
describe('CoreProcess', () => {
  // It passes on what the core prints, which here is only noise.
  beforeEach(() => {
    vi.spyOn(process.stderr, 'write').mockReturnValue(true)
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('says that the core is missing, at every try', async () => {
    const core = new CoreProcess('no-such-folder/bsim-core', [])
    const first = core.start()
    await expect(first).rejects.toThrow('Run "cargo build"')
    const second = core.start()
    expect(second).not.toBe(first)
    await expect(second).rejects.toThrow('Run "cargo build"')
    expect(core.isRunning).toBe(false)
    await core.stop()
  })

  it('says what the core printed when it ends before it has a port', async () => {
    const core = new CoreProcess(process.execPath, [])
    const address = core.start()
    expect(core.isRunning).toBe(true)
    await expect(address).rejects.toThrow(/Cannot find module .*serve/)
    expect(core.isRunning).toBe(false)
    expect(core.port).toBeUndefined()
    await expect(core.restart()).rejects.toThrow(/Cannot find module .*serve/)
  })
})
