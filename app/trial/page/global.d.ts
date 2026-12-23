import type { TrialApi } from '../api'

declare global {
  interface Window {
    /** Missing when the page is open in a browser instead of the app. */
    readonly trial?: TrialApi
  }
}
