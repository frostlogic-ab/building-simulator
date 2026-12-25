// What is needed to sign the packages. docs/release.md says what each one is and where it comes from.
// These are the same names as in the oIDE repository, so that the same keys fit both.

/** The names of the environment variables with which `npm run package:pack` signs, by system. */
export const SIGNING = {
  win32: [
    'AZURE_TENANT_ID',
    'AZURE_CLIENT_ID',
    'AZURE_CLIENT_SECRET',
    'AZURE_SIGNING_ENDPOINT',
    'AZURE_SIGNING_ACCOUNT',
    'AZURE_SIGNING_PROFILE',
    'AZURE_SIGNING_PUBLISHER',
  ],
  darwin: [
    'CSC_LINK',
    'CSC_KEY_PASSWORD',
    'MAC_SIGNING_IDENTITY',
    'APPLE_API_KEY',
    'APPLE_API_KEY_ID',
    'APPLE_API_ISSUER',
  ],
}

/** The names of those that are not set. Never their values, because this ends up in logs. */
export function missingForSigning(env, systems = Object.keys(SIGNING)) {
  return systems.flatMap((system) => SIGNING[system]).filter((name) => !env[name]?.trim())
}
