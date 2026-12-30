// Empties the folders of Rust builds when they have grown too large. Cargo never removes an old
// build, so without this they grow with every change. The next build then starts from nothing.
//
//   node scripts/trim-build.mjs [ROOT] [GIGABYTES]
//
// The checks run it before they build. A folder that is in use is kept. That can only be seen on
// Windows, so elsewhere it does nothing:
// - Cargo holds a file open while it builds, and Windows does not rename a folder with an open file.
// - Windows does not open a program for writing while it runs.

import {
  closeSync,
  existsSync,
  lstatSync,
  openSync,
  readdirSync,
  renameSync,
  rmSync,
} from 'node:fs'
import { join, resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'

/** One build with all tests takes about 8 GB. */
const LIMIT = 12
const OLD = '.old-'

const root = resolve(process.argv[2] ?? join(import.meta.dirname, '..'))
const limit = Number(process.argv[3] ?? LIMIT) * 1e9

function sizeOf(folder) {
  let size = 0
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name)
    if (entry.isDirectory()) size += sizeOf(path)
    // A build that runs may have removed it since.
    else size += lstatSync(path, { throwIfNoEntry: false })?.size ?? 0
  }
  return size
}

function remove(folder) {
  try {
    rmSync(folder, { recursive: true, force: true, maxRetries: 3 })
  } catch (error) {
    console.log(`Could not remove all of ${folder} (${error.code}). The next run tries again.`)
  }
}

/** Whether a program in this folder runs, such as a test. */
function runs(folder) {
  return readdirSync(folder, { recursive: true }).some((name) => {
    if (!name.endsWith('.exe')) return false
    try {
      closeSync(openSync(join(folder, name), 'r+'))
      return false
    } catch (error) {
      return error.code !== 'ENOENT'
    }
  })
}

/** Looks more than once, because `cargo test` starts one program after the other. */
async function isInUse(folder) {
  try {
    for (let look = 0; look < 3; look++) {
      if (look > 0) await wait(500)
      if (runs(folder)) return true
    }
    return false
  } catch (error) {
    // A build has just removed a folder that we were looking in.
    if (error.code === 'ENOENT') return true
    throw error
  }
}

async function trim(target) {
  const folders = () =>
    readdirSync(target, { withFileTypes: true }).filter((entry) => entry.isDirectory())
  // What an earlier run could not finish.
  for (const { name } of folders()) if (name.startsWith(OLD)) remove(join(target, name))

  const size = sizeOf(target)
  if (!(size > limit)) return
  console.log(`${target} has grown to ${(size / 1e9).toFixed(1)} GB, so it is emptied.`)
  for (const { name } of folders()) {
    if (await isInUse(join(target, name))) {
      console.log(`Kept ${name}, because it is in use.`)
      continue
    }
    const old = join(target, `${OLD}${process.pid}-${name}`)
    try {
      renameSync(join(target, name), old)
    } catch (error) {
      console.log(`Kept ${name}, because a build uses it (${error.code}).`)
      continue
    }
    remove(old)
  }
}

if (process.platform === 'win32') {
  const trials = join(root, 'trials')
  const packages = existsSync(trials) ? readdirSync(trials).map((name) => join(trials, name)) : []
  for (const folder of [root, ...packages]) {
    const target = join(folder, 'target')
    if (!existsSync(target)) continue
    try {
      await trim(target)
    } catch (error) {
      // Never a reason for a check to fail.
      console.log(`Could not look through ${target}: ${error.message}`)
    }
  }
}
