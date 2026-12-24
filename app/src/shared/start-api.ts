// What the start page and the main process tell each other.
import type { Chosen, TemplateInfo } from './api'

/** What a building is, in short. */
export interface BuildingSummary {
  readonly name: string
  /** Where it stands, for example `Stockholm`. */
  readonly place: string | null
  /** The id of the template that it was copied from. */
  readonly template: string | null
}

/** A building that was open before. */
export interface RecentBuilding extends BuildingSummary {
  /** The complete path. It tells buildings apart. */
  readonly folder: string
  readonly folderName: string
  /** When it was opened last, in the time of the computer. */
  readonly openedAt: string
  /** The simulated time at which it goes on, or `null` when it begins from its start. */
  readonly leftAt: string | null
}

/** A template with its picture in place of the path of that: an address that the page can show. */
export type Template = TemplateInfo

/** Everything that can be opened. */
export interface Choice {
  /** Those of the app, and then the user's own. */
  readonly templates: readonly Template[]
  /** What is wrong with templates that are not in the list. */
  readonly problems: readonly string[]
  /** The last one is the first. */
  readonly recent: readonly RecentBuilding[]
  /** The building that is open: its folder, and the template that it was copied from. */
  readonly open: { readonly folder: string; readonly template: string | null } | null
  /** The folder that copies of templates are made in. */
  readonly copiesIn: string
}

/** What was chosen, by the ids of the options. The others keep their default. */
export type ChosenOptions = Readonly<Record<string, Chosen>>

/** Another building opens, or the one that is open closes. */
export interface Change {
  readonly kind: 'opening' | 'closing'
  readonly name: string
}

/** What the page can do with whole buildings. When something fails, the app tells the user why. */
export interface BuildingsApi {
  /** The building that is open, or that opens now. Without one, the page shows the start page. */
  readonly openBuilding: () => Promise<BuildingSummary | null>
  readonly choice: () => Promise<Choice>
  /**
   * Makes a building from a template and opens it. This and the next two end when the page is about
   * to start anew, or when it is clear that nothing changes.
   */
  readonly startFromTemplate: (template: string, options: ChosenOptions) => Promise<void>
  /** Goes on with a building from the list of recent ones, as it was when it was left. */
  readonly openRecent: (folder: string) => Promise<void>
  /** Lets the user look for the folder of a building. */
  readonly browse: () => Promise<void>
  /** Saves the building that is open as a template. Gives the reason when it could not. */
  readonly saveAsTemplate: (name: string) => Promise<string | null>
  /** Calls `listener` before the building changes. */
  readonly onChange: (listener: (change: Change) => void) => void
  /** Calls `listener` when the user wants to save the building as a template. */
  readonly onSaveAsTemplate: (listener: () => void) => void
}
