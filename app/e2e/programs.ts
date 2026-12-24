import { execFileSync } from 'node:child_process'
import { expect, type ElectronApplication } from '@playwright/test'

const run = (program: string, ...args: string[]) =>
  execFileSync(program, args, { encoding: 'utf8' })

/** The process id of the app. That of `app.process()` can be of a shell around it. */
export const pidOf = (app: ElectronApplication) => app.evaluate(() => process.pid)

/** The process ids of the programs with this name that this app runs. */
async function programsOf(app: ElectronApplication, name: string): Promise<number[]> {
  const parent = String(await pidOf(app))
  const output =
    process.platform === 'win32'
      ? run(
          'powershell.exe',
          '-NoProfile',
          '-Command',
          `(Get-CimInstance Win32_Process -Filter "ParentProcessId=${parent} and Name='${name}.exe'").ProcessId; exit 0`,
        )
      : run('sh', '-c', `pgrep -P ${parent} -x ${name} || true`)
  return output.split(/\s+/).filter(Boolean).map(Number)
}

/** The process id of the only core that this app runs. */
export async function coreOf(app: ElectronApplication): Promise<number> {
  const cores = await programsOf(app, 'bsim-core')
  expect(cores).toHaveLength(1)
  return cores[0] ?? NaN
}

/** The process id of the only BMS that this app runs, once it does. */
export async function bmsOf(app: ElectronApplication): Promise<number> {
  let programs: number[] = []
  await expect
    .poll(async () => (programs = await programsOf(app, 'bsim-bms')), { timeout: 15_000 })
    .toHaveLength(1)
  return programs[0] ?? NaN
}
