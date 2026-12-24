// What `npm run package` puts into the installer for Windows and the disk image for macOS.
// scripts/prepare-package.mjs makes the core, the BMS and the licences first.

import { platform } from 'node:process'

// What the BMS writes while it runs. Git ignores the same files.
const buildingFiles = ['**/*', '!**/bms/devices/*.csv', '!**/bms/data/**', '!**/control.json.new']

const programs =
  platform === 'win32' ? ['bsim-core.exe', 'bsim-bms.exe'] : ['bsim-core', 'bsim-bms']

/** @type {import('electron-builder').Configuration} */
export default {
  // Windows and macOS know the app by this. Never change it, or an update becomes a second app.
  appId: 'se.frostlogic.building-simulator',
  copyright: 'Copyright © 2026 Georges Chitiga',
  directories: { output: 'dist' },
  // The app has no native npm packages.
  npmRebuild: false,
  // The 3D trial is also in out/, and is not part of the app.
  files: ['package.json', 'out/main/**', 'out/preload/**', 'out/renderer/**'],
  // src/main/index.ts finds these in process.resourcesPath.
  extraResources: [
    { from: '../target/release', to: 'bin', filter: programs },
    { from: '../buildings', to: 'buildings', filter: buildingFiles },
    { from: '../templates', to: 'templates', filter: buildingFiles },
    { from: '../equipment', to: 'equipment' },
    { from: '../examples', to: 'examples', filter: ['**/*', '!test.mjs'] },
    { from: 'out/licences', to: 'licences' },
  ],
  win: {
    target: [{ target: 'nsis', arch: ['x64'] }],
    artifactName: 'Building-Simulator-${version}-windows-x64.${ext}',
  },
  // It installs for one user and never asks for an administrator, so it needs no helper for that.
  nsis: { packElevateHelper: false },
  mac: {
    target: [{ target: 'dmg', arch: ['arm64'] }],
    artifactName: 'Building-Simulator-${version}-macos-arm64.${ext}',
    category: 'public.app-category.developer-tools',
    // An ad-hoc signature. Apple Silicon starts no program without one.
    identity: '-',
    // Only programs with a developer certificate can use it. The app would not start.
    hardenedRuntime: false,
  },
}
