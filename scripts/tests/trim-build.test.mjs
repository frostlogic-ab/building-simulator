// Runs trim-build.mjs on small made-up folders, with a limit of 1 kB.

import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import {
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'

const onWindows = { skip: process.platform !== 'win32' && 'It only does something on Windows' }

function project(t, sizes) {
  const root = mkdtempSync(join(tmpdir(), 'trim-build-'))
  t.after(() => rmSync(root, { recursive: true, maxRetries: 5 }))
  for (const [folder, size] of Object.entries(sizes)) {
    mkdirSync(join(root, folder), { recursive: true })
    writeFileSync(join(root, folder, 'file'), 'x'.repeat(size))
  }
  return root
}

function trim(root) {
  const script = join(import.meta.dirname, '../trim-build.mjs')
  const { status, stdout } = spawnSync(process.execPath, [script, root, '0.000001'], {
    encoding: 'utf8',
  })
  assert.equal(status, 0)
  return stdout
}

test('keeps a build below the limit', onWindows, (t) => {
  const root = project(t, { 'target/debug/build': 900 })
  assert.equal(trim(root), '')
  assert.ok(existsSync(join(root, 'target/debug/build/file')))
})

test('empties only build folders above the limit', onWindows, (t) => {
  const root = project(t, {
    'target/debug/build': 600,
    'target/release/build': 600,
    'trials/co2/target/debug': 2000,
    'trials/bacnet/target/debug': 10,
    core: 5000,
  })
  assert.match(trim(root), /emptied/)
  assert.deepEqual(readdirSync(join(root, 'target')), [])
  assert.deepEqual(readdirSync(join(root, 'trials/co2/target')), [])
  assert.ok(existsSync(join(root, 'trials/bacnet/target/debug/file')))
  assert.ok(existsSync(join(root, 'core/file')))
})

test('finishes what an earlier run could not remove', onWindows, (t) => {
  const root = project(t, { 'target/.old-1-debug': 10, 'target/debug': 10 })
  trim(root)
  assert.deepEqual(readdirSync(join(root, 'target')), ['debug'])
})

test('keeps a folder with a program that runs', onWindows, async (t) => {
  const root = project(t, { 'target/debug': 2000, 'target/release': 10 })
  const program = join(root, 'target/debug/program.exe')
  copyFileSync(process.execPath, program)
  const child = spawn(program, ['-e', 'console.log(1); setInterval(() => {}, 1000)'])
  await once(child.stdout, 'data')
  try {
    assert.match(trim(root), /Kept debug/)
    assert.ok(existsSync(join(root, 'target/debug/file')))
    assert.ok(!existsSync(join(root, 'target/release')))
  } finally {
    child.kill()
    await once(child, 'exit')
  }
})

test('keeps a folder with an open file, as Cargo has while it builds', onWindows, (t) => {
  const root = project(t, { 'target/debug': 2000 })
  const lock = openSync(join(root, 'target/debug/.cargo-lock'), 'w')
  try {
    assert.match(trim(root), /Kept debug/)
    assert.ok(existsSync(join(root, 'target/debug/file')))
  } finally {
    closeSync(lock)
  }
})
