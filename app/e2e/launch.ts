import { existsSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { _electron, type ElectronApplication } from '@playwright/test'
import { builtProgram } from '../src/main/core-process'

const appFolder = join(import.meta.dirname, '..')

/** Starts the built app with a core on free ports, and its BMS. `extra` is added to its environment. */
export async function launchApp(extra: Record<string, string> = {}): Promise<ElectronApplication> {
  if (!existsSync(join(appFolder, 'out/main/index.js'))) {
    throw new Error('The app is not built. Run `npm run build` first, or use `npm run e2e`.')
  }
  for (const name of ['bsim-core', 'bsim-bms'] as const) {
    if (existsSync(builtProgram(join(appFolder, '..'), name))) continue
    throw new Error(
      `${name} is not built. Run \`cargo build\` in the root of the repository first.`,
    )
  }
  // Always test the built page as an app, whatever the shell that starts the test has set.
  const env = { ...process.env } as Record<string, string>
  delete env['ELECTRON_RENDERER_URL']
  delete env['ELECTRON_RUN_AS_NODE']
  // The equipment that the person who runs this has made is not a part of the test.
  const nobody = join(tmpdir(), 'bsim-nobody')
  // Other tests, or an app that is open, may use the usual ports.
  const usual = { BSIM_MODBUS_PORT: '0', BSIM_BACNET_PORT: '0', BSIM_USER_FOLDER: nobody }
  const app = await _electron.launch({
    args: [appFolder],
    env: { ...env, ...usual, ...extra },
  })
  const close = app.close.bind(app)
  app.close = async () => {
    // The app asks what to do with changes that are not saved, and nobody is there to answer.
    await app
      .evaluate(({ dialog }) => {
        dialog.showMessageBox = () => Promise.resolve({ response: 1, checkboxChecked: false })
      })
      .catch(() => undefined)
    await close()
  }
  return app
}
