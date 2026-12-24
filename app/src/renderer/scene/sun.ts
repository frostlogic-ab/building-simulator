import type { Point } from './geometry'

/** Where the sun stands. */
export interface Sun {
  /** Degrees above the horizon. Below zero at night. */
  altitude: number
  /** Towards the sun: x to the east, y up, z to the south. */
  direction: Point
}

const LATITUDE = 59.33
const LONGITUDE = 18.07
/** Swedish standard time is the solar time here. */
const TIME_MERIDIAN = 15

const radians = (degrees: number) => (degrees * Math.PI) / 180

/**
 * The sun over Stockholm, right within a degree. `time` is what the core sends: the local standard time without a time
 * zone, for example `2026-01-12T07:30:00.500`.
 */
export function sunOverStockholm(time: string): Sun {
  const moment = new Date(`${time}Z`)
  if (Number.isNaN(moment.getTime())) throw new Error(`"${time}" is not a date and time`)
  const startOfYear = Date.UTC(moment.getUTCFullYear(), 0, 1)
  const day = Math.floor((moment.getTime() - startOfYear) / 86_400_000) + 1
  const hour = (moment.getTime() % 86_400_000) / 3_600_000

  // The orbit makes a sundial run up to 16 minutes ahead of the clock or behind it.
  const orbit = radians((360 / 365) * (day - 81))
  const minutesAhead =
    9.87 * Math.sin(2 * orbit) -
    7.53 * Math.cos(orbit) -
    1.5 * Math.sin(orbit) +
    4 * (LONGITUDE - TIME_MERIDIAN)
  const hourAngle = radians((hour + minutesAhead / 60 - 12) * 15)
  const declination = radians(-23.44 * Math.cos(radians((360 / 365) * (day + 10))))
  const latitude = radians(LATITUDE)

  const up =
    Math.sin(latitude) * Math.sin(declination) +
    Math.cos(latitude) * Math.cos(declination) * Math.cos(hourAngle)
  const east = -Math.cos(declination) * Math.sin(hourAngle)
  const south =
    Math.sin(latitude) * Math.cos(declination) * Math.cos(hourAngle) -
    Math.cos(latitude) * Math.sin(declination)
  return { altitude: (Math.asin(up) * 180) / Math.PI, direction: [east, up, south] }
}
