// Runs tests that exist elsewhere in the repository, and gives what they have measured.

import { spawn } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import type { TestContext } from 'node:test'
import { root, temporaryFolder } from './building.mts'

/** scripts/slice-1.mjs reads this from the diagnostics of a test, for its table. */
export function report(t: TestContext, test: string, ...measured: string[]): void {
  t.diagnostic(`test: ${test}`)
  for (const it of measured) t.diagnostic(`measured: ${it}`)
}

interface Result {
  code: number | null
  stdout: string
  /** All that it has printed. */
  output: string
}

export function run(
  command: string,
  cwd = root,
  env: Record<string, string> = {},
): Promise<Result> {
  return new Promise((resolve, reject) => {
    // npx is a .cmd file on Windows, which only starts through a shell.
    const child = spawn(command, { cwd, env: { ...process.env, ...env }, shell: true })
    let [stdout, output] = ['', '']
    child.stdout.setEncoding('utf8').on('data', (text: string) => {
      stdout += text
      output += text
    })
    child.stderr.setEncoding('utf8').on('data', (text: string) => {
      output += text
    })
    child.on('error', reject)
    child.on('close', (code) => {
      resolve({ code, stdout, output })
    })
  })
}

/** Runs one test of a crate. It prints each thing that it has measured after `measured: `. */
export async function cargoTest(
  t: TestContext,
  crate: 'bsim-core' | 'bsim-bms',
  file: string,
  name: string,
): Promise<void> {
  const { code, output } = await run(
    `cargo test --release --package ${crate} --test ${file} -- --exact ${name} --include-ignored --nocapture`,
  )
  const measured = [...output.matchAll(/measured: (.*)/g)].map(([, it]) => (it ?? '').trim())
  // Cargo is also content when no test has this name.
  if (code !== 0 || !output.includes('1 passed') || measured.length === 0) {
    throw new Error(`${name} did not pass:\n${output}`)
  }
  const folder = crate === 'bsim-core' ? 'core' : 'bms'
  report(t, `${folder}/tests/${file}.rs: ${name}`, ...measured)
}

interface Suite {
  suites?: Suite[]
  specs?: {
    title: string
    ok: boolean
    tests: { annotations: { type: string; description?: string }[]; status: string }[]
  }[]
}

/**
 * Runs one end-to-end test of the app. What it has measured is in its annotations with the type
 * `measured`.
 */
export async function appTest(t: TestContext, file: string, title: string): Promise<void> {
  const results = join(temporaryFolder(), 'results.json')
  // Playwright empties the folder first, and the traces of the other tests must stay.
  const traces = `test-results/${basename(file, '.spec.ts')}`
  const { code, output } = await run(
    `npx playwright test ${file} --output ${traces} --config e2e/slice-1/playwright.config.ts --grep "${title}" --reporter list,json`,
    join(root, 'app'),
    { PLAYWRIGHT_JSON_OUTPUT_FILE: results },
  )
  if (!existsSync(results)) throw new Error(output)
  const specsIn = ({ suites = [], specs = [] }: Suite): NonNullable<Suite['specs']> => [
    ...specs,
    ...suites.flatMap(specsIn),
  ]
  const [spec, ...others] = specsIn(JSON.parse(readFileSync(results, 'utf8')) as Suite)
  const annotations = spec?.tests.flatMap((it) => it.annotations) ?? []
  const measured = annotations.filter(({ type }) => type === 'measured')
  const isSkipped = spec?.tests.some(({ status }) => status === 'skipped')
  if (code !== 0 || !spec?.ok || isSkipped || others.length > 0 || measured.length === 0) {
    throw new Error(`"${title}" did not pass:\n${output}`)
  }
  report(t, `app/${file}: ${spec.title}`, ...measured.map(({ description }) => description ?? ''))
}
