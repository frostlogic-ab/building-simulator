import { test } from 'node:test'
import { appTest } from './existing.mts'

test('5. An unrelated Modbus program reads both devices and writes a setpoint, and the app follows', (t) =>
  appTest(
    t,
    'e2e/slice-1/outside-client.spec.ts',
    'shows what an unrelated Modbus program writes in 3D, in the panel and in the activity list',
    'e2e/slice-1/playwright.config.ts',
  ))
