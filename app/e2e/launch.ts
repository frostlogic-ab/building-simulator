import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { _electron, type ElectronApplication } from '@playwright/test'
import { builtProgram } from '../src/main/core-process'

const appFolder = join(import.meta.dirname, '..')

/** Starts the built app with a core on free ports. `extra` is added to its environment. */
export async function launchApp(extra: Record<string, string> = {}): Promise<ElectronApplication> {
  if (!existsSync(join(appFolder, 'out/main/index.js'))) {
    throw new Error('The app is not built. Run `npm run build` first, or use `npm run e2e`.')
  }
  if (!existsSync(builtProgram(join(appFolder, '..'), 'bsim-core'))) {
    throw new Error('The core is not built. Run `cargo build` in the root of the repository first.')
  }
  // Always test the built page as an app, whatever the shell that starts the test has set.
  const env = { ...process.env } as Record<string, string>
  delete env['ELECTRON_RENDERER_URL']
  delete env['ELECTRON_RUN_AS_NODE']
  // Other tests, or an app that is open, may use the usual ports.
  return _electron.launch({ args: [appFolder], env: { ...env, BSIM_MODBUS_PORT: '0', ...extra } })
}
