// Downloads a year of real weather for a place in Sweden from SMHI, and writes it to
// assets/weather/ in the format of the project. Run by a developer: the app never downloads
// anything.
//
//   node scripts/fetch-weather.mjs NAME LATITUDE LONGITUDE YEAR
//   node scripts/fetch-weather.mjs Stockholm 59.3417 18.0549 2019
//
// Temperature, humidity, wind and precipitation are measured at the nearest stations that have nearly
// every hour of the year. The sun is from STRÅNG, SMHI's model for solar radiation, at the place itself. It has the
// diffuse sun from 2017-04-18, so 2018 is the first whole year.
//
// Afterwards, add a new file to assets/CREDITS.md, with the credit text that this prints, and to
// YEARS in core/src/physics/weather.rs. `node scripts/check-assets.mjs` checks the first.

import { mkdirSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'

const LICENCE = 'CC BY 4.0 SE'
const TERMS = 'https://www.smhi.se/data/om-smhis-data/villkor-for-anvandning'
/** What https://strang.smhi.se/extraction/ asks everyone to write who uses its data. */
const STRANG_CREDIT =
  'STRÅNG data used here are from the Swedish Meteorological and Hydrological Institute (SMHI), and were produced with support from the Swedish Radiation Protection Authority and the Swedish Environmental Agency.'

const STATIONS = 'https://opendata-download-metobs.smhi.se/api/version/1.0/parameter'
const SUN = 'https://opendata-download-metanalys.smhi.se/api/category/strang1g/version/1'

/** SMHI's numbers for what it measures and calculates. */
const MEASURED = [
  { column: 'temperature_c', name: 'temperature', parameter: 1 },
  { column: 'humidity_percent', name: 'humidity', parameter: 6 },
  { column: 'wind_speed_m_s', name: 'wind', parameter: 4 },
  // Rain, and snow as water, in the hour before. A line between two hours would make up rain.
  { column: 'precipitation_mm', name: 'precipitation', parameter: 7, whenMissing: 0 },
]
const CALCULATED = [
  { column: 'global_sun_w_m2', name: 'global sun', parameter: 117 },
  { column: 'direct_sun_w_m2', name: 'direct sun', parameter: 118 },
  { column: 'diffuse_sun_w_m2', name: 'diffuse sun', parameter: 122 },
]
/** The order in the file. */
const COLUMNS = [
  'temperature_c',
  'humidity_percent',
  'wind_speed_m_s',
  'global_sun_w_m2',
  'direct_sun_w_m2',
  'diffuse_sun_w_m2',
  'precipitation_mm',
]

/** A station further away has another climate, in km. */
const FURTHEST = 30
/** A station with more missing hours than this, in all or in a row, is passed over. */
const MOST_MISSING = 100
const LONGEST_GAP = 24

const HOUR = 3_600_000
/** Swedish standard time is this far ahead of UTC, all year. */
const AHEAD = HOUR

const [name, ...numbers] = process.argv.slice(2)
const [latitude, longitude, year] = numbers.map(Number)
if (!/^\p{L}[\p{L} -]*$/u.test(name ?? '') || !Number.isInteger(year) || !(latitude && longitude)) {
  console.error('Usage: node scripts/fetch-weather.mjs NAME LATITUDE LONGITUDE YEAR')
  process.exit(1)
}

/** Every hour of the year on Swedish clocks, in milliseconds of UTC. */
const hours = []
for (let hour = Date.UTC(year, 0, 1); hour < Date.UTC(year + 1, 0, 1); hour += HOUR) {
  hours.push(hour - AHEAD)
}

const columns = []
for (const { column, name: what, parameter, whenMissing } of MEASURED) {
  const { station, values } = await nearestStation(what, parameter)
  columns.push({ column, what, station, ...filled(values, whenMissing) })
}
for (const { column, name: what, parameter } of CALCULATED) {
  const values = await calculated(parameter)
  const { missing, longest } = gaps(values)
  if (missing > MOST_MISSING || longest > LONGEST_GAP) {
    fail(`STRÅNG lacks ${missing} hours of ${what} in ${year}`)
  }
  columns.push({ column, what, ...filled(values) })
}

const measuredAt = Map.groupBy(columns.slice(0, MEASURED.length), ({ station }) => station.name)
const stations = [...measuredAt].map(
  ([station, its]) => `${its.map(({ what }) => what).join(' and ')} at ${station}`,
)
const changes = columns.filter(({ missing }) => missing > 0)
const filledIn = changes.map(({ what, missing }) => `${missing} of ${what}`).join(', ')
const credit =
  `Weather data from SMHI, ${LICENCE}: ${stations.join(', ')}, and sun from the STRÅNG model, ${year}. ` +
  `Changed: the hours are in Swedish standard time${filledIn && ', and missing ones are filled in'}. ` +
  STRANG_CREDIT
const header = {
  place: name,
  latitude,
  longitude,
  source: 'https://opendata.smhi.se',
  licence: LICENCE,
  terms: TERMS,
  credit,
  'filled in': filledIn ? `hours that are missing: ${filledIn}` : 'nothing',
  time: 'Swedish standard time (UTC+1) all year. Each value is for the full hour.',
  'made by': 'scripts/fetch-weather.mjs',
}
const inOrder = COLUMNS.map((name) => columns.find(({ column }) => column === name))
const lines = [
  ...Object.entries(header).map(([key, value]) => `# ${key}: ${value}`),
  ['time', ...COLUMNS].join(),
  ...hours.map((hour, i) => {
    const time = new Date(hour + AHEAD).toISOString().slice(0, 16)
    return [time, ...inOrder.map(({ values }) => Number(values[i].toFixed(1)))].join()
  }),
]

const folder = join(import.meta.dirname, '..', 'assets', 'weather')
const plain = name.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replaceAll(' ', '-')
const file = join(folder, `${plain}-${year}.csv`)
mkdirSync(folder, { recursive: true })
writeFileSync(file, `${lines.join('\n')}\n`)
console.log(
  `${hours.length} hours in ${relative(process.cwd(), file)}. Filled in: ${filledIn || 'nothing'}.`,
)
console.log(`\nThe credit text for assets/CREDITS.md:\n${credit}`)

/** What the nearest station with nearly the whole year has measured. */
async function nearestStation(what, parameter) {
  const { station: all } = JSON.parse(await download(`${STATIONS}/${parameter}.json`))
  const near = all
    .map((it) => ({ ...it, distance: distanceTo(it) }))
    .filter((it) => it.distance <= FURTHEST && it.from <= hours[0] && it.to >= hours.at(-1))
    .sort((a, b) => a.distance - b.distance || Number(b.active) - Number(a.active))
  for (const station of near) {
    const path = `${STATIONS}/${parameter}/station/${station.id}/period/corrected-archive/data.csv`
    const values = readArchive(await download(path))
    const { missing, longest } = gaps(values)
    const found = `${what}: ${station.name}, ${station.distance.toFixed(1)} km away, lacks ${missing} hours, at most ${longest} in a row`
    if (missing <= MOST_MISSING && longest <= LONGEST_GAP) {
      console.log(found)
      return { station, values }
    }
    console.log(`${found}: passed over`)
  }
  return fail(`no station within ${FURTHEST} km has ${what} for ${year}`)
}

/** Rows such as `2019-01-01;00:00:00;5.1;G;…`, below some lines about the station. Times are UTC. */
function readArchive(text) {
  const measured = new Map()
  for (const line of text.split(/\r?\n/)) {
    const [date, time, value] = line.split(';')
    if (/^\d{4}-\d\d-\d\d$/.test(date) && value !== '') {
      measured.set(Date.parse(`${date}T${time}Z`), Number(value))
    }
  }
  return hours.map((hour) => measured.get(hour))
}

async function calculated(parameter) {
  const day = (time) => new Date(time).toISOString().slice(0, 10)
  const place = `lon/${longitude}/lat/${latitude}`
  const path = `${SUN}/geotype/point/${place}/parameter/${parameter}/data.json`
  // The last day is counted up to its first hour, so ask for one more.
  const text = await download(
    `${path}?from=${day(hours[0])}&to=${day(hours.at(-1) + 24 * HOUR)}&interval=hourly`,
  )
  const values = new Map(JSON.parse(text).map((it) => [Date.parse(it.date_time), it.value]))
  // A missing value is -999.
  return hours.map((hour) => (values.get(hour) >= 0 ? values.get(hour) : undefined))
}

function gaps(values) {
  let [missing, longest, run] = [0, 0, 0]
  for (const value of values) {
    run = value === undefined ? run + 1 : 0
    if (run > 0) missing += 1
    longest = Math.max(longest, run)
  }
  return { missing, longest }
}

/**
 * Puts a straight line where values are missing, or `whenMissing` if there is one. At the ends, it
 * holds the nearest value.
 */
function filled(values, whenMissing) {
  const known = values.flatMap((value, i) => (value === undefined ? [] : [i]))
  const all = values.map((value, i) => {
    if (value !== undefined) return value
    if (whenMissing !== undefined) return whenMissing
    const after = known.find((it) => it > i) ?? known.at(-1)
    const before = known.findLast((it) => it < i) ?? after
    if (before === after || after < i) return values[after]
    return values[before] + ((values[after] - values[before]) * (i - before)) / (after - before)
  })
  return { values: all, missing: gaps(values).missing }
}

/** In km, near enough for places in the same region. */
function distanceTo(station) {
  const north = (station.latitude - latitude) * 111.2
  const east = (station.longitude - longitude) * 111.2 * Math.cos((latitude * Math.PI) / 180)
  return Math.hypot(north, east)
}

async function download(url) {
  const answer = await fetch(url)
  if (!answer.ok) fail(`${url} answered ${answer.status}`)
  return answer.text()
}

function fail(reason) {
  console.error(reason)
  process.exit(1)
}
