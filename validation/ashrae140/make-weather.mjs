// Downloads the weather of the ASHRAE 140 cases from the Modelica Buildings Library, and writes it
// to denver.csv in the format that the engine reads. Run by a developer:
//
//   node validation/ashrae140/make-weather.mjs

import { createHash } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

const VERSION = 'v14.0.0'
const FILE = 'USA_CO_Denver.Intl.AP.725650_TMY3.mos'
const SOURCE = `https://raw.githubusercontent.com/lbl-srg/modelica-buildings/${VERSION}/Buildings/Resources/weatherdata/${FILE}`
/** Of the file that denver.csv was made from. */
const SHA256 = '13f5a77b445b558dd162880a98e00ecaffe3bf567d88ca8581dfa88b589fbb48'
const HOURS = 8760
/** Any year without a 29 February will do: only the way of the sun follows from it. */
const YEAR = 2017

/** The columns of the library file, counted from 0. */
const COLUMNS = {
  temperature_c: { from: 1, isAtTheHour: true },
  humidity_percent: { from: 3, isAtTheHour: true },
  wind_speed_m_s: { from: 16, isAtTheHour: true },
  global_sun_w_m2: { from: 8 },
  direct_sun_w_m2: { from: 9 },
  diffuse_sun_w_m2: { from: 10 },
}

const answer = await fetch(SOURCE)
if (!answer.ok) throw new Error(`${SOURCE} answered ${answer.status}`)
const text = await answer.text()
const sha256 = createHash('sha256').update(text).digest('hex')
if (sha256 !== SHA256) throw new Error(`The file has changed: its SHA-256 is ${sha256}`)

const rows = text
  .split(/\r?\n/)
  .filter((line) => /^\d/.test(line))
  .map((line) => line.split('\t').map(Number))
if (rows.length !== HOURS || rows.some(([time], hour) => time !== hour * 3600)) {
  throw new Error('The file does not have every hour of a year')
}

// The sun in a row is the mean of the hour before it, so it belongs to half an hour earlier. The
// other values are for the full hour itself. The clocks of the cases are half an hour ahead, so
// that the sun of each row is right at a full hour. The others are then halfway between two rows.
const value = (hour, { from, isAtTheHour }) => {
  const here = rows[hour][from]
  if (!isAtTheHour) return here
  return (rows[Math.max(hour - 1, 0)][from] + here) / 2
}

const header = {
  place: 'Denver International Airport',
  latitude: 39.83,
  longitude: -104.65,
  source: SOURCE,
  licence: 'BSD-type licence of the Modelica Buildings Library, see README.md',
  credit:
    'Typical weather year TMY3 for station 725650 from the National Renewable Energy Laboratory (NREL), as in the Modelica Buildings Library 14.0.0. Changed: the clocks are half an hour ahead of Mountain Standard Time.',
  time: 'UTC-6:30 all year, half an hour ahead of Mountain Standard Time. Each value is for the full hour.',
  'made by': 'validation/ashrae140/make-weather.mjs',
}
const lines = [
  ...Object.entries(header).map(([key, text]) => `# ${key}: ${text}`),
  ['time', ...Object.keys(COLUMNS)].join(),
  ...rows.map((_, hour) => {
    const time = new Date(Date.UTC(YEAR, 0, 1, hour)).toISOString().slice(0, 16)
    const values = Object.values(COLUMNS).map((column) => Number(value(hour, column).toFixed(2)))
    return [time, ...values].join()
  }),
]
writeFileSync(join(import.meta.dirname, 'denver.csv'), `${lines.join('\n')}\n`)
console.log(`${rows.length} hours in validation/ashrae140/denver.csv`)
