import assert from 'node:assert/strict'
import { arch, platform, version } from 'node:os'
import { test } from 'node:test'
import { report, run } from './existing.mts'

// That it all works on both systems is shown by the other tests, which run on each of them.
test('10. It works on Windows and Apple Silicon, and the licence check is clean', async (t) => {
  const system = `${platform()} ${arch()}`
  assert.ok(['win32 x64', 'darwin arm64'].includes(system), `${system} is not supported`)
  const { code, output } = await run('node scripts/check.mjs licences')
  assert.equal(code, 0, output)
  const counts = [...output.matchAll(/^(npm packages|Asset files) .*: (\d+) of (\d+)\.$/gm)]
  assert.equal(counts.length, 2, output)
  assert.match(output, /licenses ok/)
  report(
    t,
    'scripts/check.mjs licences',
    `${system} (${version()})`,
    `licences accepted: all Rust crates, ${counts.map(([, what = '', ok = '', all = '']) => `${ok} of ${all} ${what === 'Asset files' ? 'asset files' : what}`).join(', ')}`,
  )
})
