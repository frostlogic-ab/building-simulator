import { existsSync } from 'node:fs'
import { cp, mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { basename, join, resolve, sep } from 'node:path'
import { _electron, type ElectronApplication } from '@playwright/test'
import { builtProgram } from '../src/main/core-process'

const appFolder = join(import.meta.dirname, '..')
const repository = join(appFolder, '..')

/**
 * Starts the built app with a core on free ports, and its BMS. `extra` is added to its environment.
 * `BSIM_BUILDING` in it is the building to open, or empty for the start page. Without it, that is
 * `buildings/one-room`. A building of the repository is copied first, because the app writes in it.
 * `switches` are for Chromium, such as `--disable-gpu-vsync`.
 */
export async function launchApp(
  extra: Record<string, string> = {},
  switches: readonly string[] = [],
): Promise<ElectronApplication> {
  if (!existsSync(join(appFolder, 'out/main/index.js'))) {
    throw new Error('The app is not built. Run `npm run build` first, or use `npm run e2e`.')
  }
  for (const name of ['bsim-core', 'bsim-bms'] as const) {
    if (existsSync(builtProgram(repository, name))) continue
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
  const own = await mkdtemp(join(tmpdir(), 'bsim-app-'))
  const usual = {
    // Other tests, or an app that is open, may use the usual ports.
    BSIM_MODBUS_PORT: '0',
    BSIM_BACNET_PORT: '0',
    BSIM_OPCUA_PORT: '0',
    BSIM_USER_FOLDER: nobody,
    BSIM_BUILDINGS_FOLDER: join(own, 'buildings'),
    ...extra,
    BSIM_BUILDING: await ownBuilding(
      extra['BSIM_BUILDING'] ?? join(repository, 'buildings/one-room'),
      own,
    ),
  }
  const app = await _electron.launch({
    // The app remembers there which buildings were open.
    args: [`--user-data-dir=${join(own, 'user-data')}`, ...switches, appFolder],
    env: { ...env, ...usual },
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
    await rm(own, { recursive: true, force: true, maxRetries: 10 }).catch(() => undefined)
  }
  return app
}

async function ownBuilding(folder: string, own: string): Promise<string> {
  if (!folder || !resolve(folder).startsWith(resolve(repository) + sep)) return folder
  const copy = join(own, basename(folder))
  await cp(folder, copy, { recursive: true, filter: (path) => basename(path) !== 'data' })
  return copy
}
