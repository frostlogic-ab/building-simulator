import { test } from 'node:test'
import { appTest } from './existing.mts'

test('8. A change in the app is visible in 3D within one second at 1×', (t) =>
  appTest(
    t,
    'e2e/changes.spec.ts',
    'shuts the heating, and shows it in 3D within a second at 1x',
  ))
