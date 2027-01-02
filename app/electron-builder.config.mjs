// What `npm run package` puts into the installer for Windows and the disk image for macOS.
// scripts/prepare-package.mjs makes the core, the BMS and the licences first.
//
// Without anything else, the package is for tests and is not signed. With BSIM_SIGN=true it is signed
// with the keys in the environment, and nothing is made without them: see docs/release.md.

import { env, platform } from 'node:process'
import { missingForSigning } from '../scripts/signing.mjs'

// What the BMS writes while it runs. Git ignores the same files.
const buildingFiles = ['**/*', '!**/bms/devices/*.csv', '!**/bms/data/**', '!**/control.json.new']

const programs =
  platform === 'win32' ? ['bsim-core.exe', 'bsim-bms.exe'] : ['bsim-core', 'bsim-bms']

const isSigned = env.BSIM_SIGN === 'true'
if (isSigned) {
  const missing = missingForSigning(env, [platform])
  if (missing.length > 0) {
    throw new Error(
      `The package cannot be signed, because these are not set: ${missing.join(', ')}.`,
    )
  }
}

/** @type {import('electron-builder').Configuration} */
export default {
  // Windows and macOS know the app by this. Never change it, or an update becomes a second app.
  appId: 'se.frostlogic.building-simulator',
  copyright: 'Copyright © 2026 Georges Chitiga',
  directories: { output: 'dist' },
  // The app has no native npm packages.
  npmRebuild: false,
  // Otherwise a file that could not be signed is only a warning.
  forceCodeSigning: isSigned,
  // The 3D trial is also in out/, and is not part of the app.
  files: ['package.json', 'out/main/**', 'out/preload/**', 'out/renderer/**'],
  // src/main/index.ts finds these in process.resourcesPath.
  extraResources: [
    { from: '../target/release', to: 'bin', filter: programs },
    { from: '../templates', to: 'templates', filter: buildingFiles },
    { from: '../equipment', to: 'equipment' },
    { from: '../examples', to: 'examples', filter: ['**/*', '!test.mjs'] },
    { from: 'out/changes.html', to: 'changes.html' },
    { from: 'out/limits.html', to: 'limits.html' },
    { from: 'out/licences', to: 'licences' },
  ],
  win: {
    target: [{ target: 'nsis', arch: ['x64'] }],
    artifactName: 'Building-Simulator-${version}-windows-x64.${ext}',
    // Every .exe is signed: the app, the core, the BMS, the installer and the one that removes the app.
    ...(isSigned && {
      azureSignOptions: {
        endpoint: env.AZURE_SIGNING_ENDPOINT,
        codeSigningAccountName: env.AZURE_SIGNING_ACCOUNT,
        certificateProfileName: env.AZURE_SIGNING_PROFILE,
        publisherName: env.AZURE_SIGNING_PUBLISHER,
      },
    }),
  },
  // It installs for one user and never asks for an administrator, so it needs no helper for that.
  nsis: { packElevateHelper: false },
  mac: {
    target: [{ target: 'dmg', arch: ['arm64'] }],
    artifactName: 'Building-Simulator-${version}-macos-arm64.${ext}',
    category: 'public.app-category.developer-tools',
    extendInfo: {
      // macOS shows it when it asks whether the app may reach the local network. It also asks for
      // the core, because it holds the app responsible for the programs that it starts.
      NSLocalNetworkUsageDescription:
        'You have opened the simulated devices to your local network. Building Simulator needs this to answer the computers there that connect to them.',
    },
    ...(isSigned
      ? {
          identity: env.MAC_SIGNING_IDENTITY,
          // Apple notarises only programs with it.
          hardenedRuntime: true,
          entitlements: 'build/entitlements.mac.plist',
          entitlementsInherit: 'build/entitlements.mac.plist',
          notarize: true,
        }
      : {
          // An ad-hoc signature. Apple Silicon starts no program without one.
          identity: '-',
          // Only programs with a developer certificate can use it. The app would not start.
          hardenedRuntime: false,
          notarize: false,
        }),
  },
  // .github/workflows/package.yml then has the disk image itself notarised too.
  dmg: { sign: isSigned },
}
