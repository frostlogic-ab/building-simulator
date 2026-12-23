# Contributing

## App (Electron)

### Before you start

1. Install [Node.js](https://nodejs.org) 22.12 or later.
2. In `app/`, run `npm ci`. It also downloads Electron.

### Commands

Run these in `app/`.

| Task | Command |
|---|---|
| Start the app with hot reload | `npm run dev` |
| Build | `npm run build` |
| Format | `npm run format` |
| Lint and check the format | `npm run lint` |
| Check the types | `npm run typecheck` |
| Unit tests | `npm test` |
| Build and run the end-to-end tests | `npm run e2e` |
| Run one end-to-end test on the last build | `npx playwright test e2e/start.spec.ts` |

The linter, the type check and all tests must pass before a change is merged. Commit `package-lock.json` when it changes.

### Where the code goes

| Folder | Content |
|---|---|
| `src/main/` | The main process: windows and access to the computer |
| `src/preload/` | The only bridge between the page and the main process. `api.ts` lists what the page can reach |
| `src/renderer/` | The page: 3D view and panels |
| `tests/unit/` | Unit tests (Vitest) |
| `e2e/` | Tests that start the built app (Playwright) |

The page runs in a sandbox without Node. To give it something new, add it to `src/preload/api.ts` as one narrow function, never a general one such as "read any file".
