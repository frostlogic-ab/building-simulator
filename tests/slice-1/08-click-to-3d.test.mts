import { test } from 'node:test'
import { appTest } from './existing.mts'

test('8. A change in the app is visible in 3D within one second at 1×', (t) =>
  appTest(t, 'e2e/slice-1/click-to-3d.spec.ts', 'shows a shut valve in 3D within a second at 1x'))
