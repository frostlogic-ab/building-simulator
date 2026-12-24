import type { Recording, RecordingInfo } from '../../shared/api'
import { formatNumber } from './format'

/** The intervals to choose from, in simulated seconds, and what each is good for. */
export const INTERVALS = [
  { seconds: 0.5, name: 'Every half second', use: 'every step of the building' },
  { seconds: 1, name: 'Every second', use: 'smooth in real time' },
  { seconds: 10, name: 'Every 10 seconds', use: 'for hours and days' },
  { seconds: 60, name: 'Every minute', use: 'for weeks' },
] as const

/** For example `1:02:30`, or `26:00:00` after a day and two hours. */
export function formatDuration(seconds: number): string {
  const whole = Math.floor(seconds)
  const two = (value: number) => String(value).padStart(2, '0')
  const [hours, minutes] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60]
  return `${String(hours)}:${two(minutes)}:${two(whole % 60)}`
}

/** The size of a file, for example `3.4 MB`. */
export function formatSize(bytes: number): string {
  if (bytes < 1e6) return `${formatNumber(Math.ceil(bytes / 1e3))} kB`
  if (bytes < 1e9) return `${formatNumber(bytes / 1e6, bytes < 1e7 ? 1 : 0)} MB`
  return `${formatNumber(bytes / 1e9, 1)} GB`
}

/** `seconds` after a simulated time such as `2026-01-12T07:30:00`, in the same form. */
export function timeAfter(time: string, seconds: number): string {
  // Reading it as UTC keeps the time zone of this computer out of it.
  return new Date(Date.parse(`${time}Z`) + seconds * 1000).toISOString().slice(0, 19)
}

/** For example `Mon 12 Jan, 07:30`. */
export function formatMoment(time: string): string {
  const [weekday, day, month] = new Date(`${time}Z`).toUTCString().split(/,? /)
  return `${weekday ?? ''} ${String(Number(day))} ${month ?? ''}, ${time.slice(11, 16)}`
}

/** From when to when, with the day only once if it is the same. */
export function formatPeriod(from: string, to: string): string {
  const isSameDay = from.slice(0, 10) === to.slice(0, 10)
  return `${formatMoment(from)} – ${isSameDay ? to.slice(11, 16) : formatMoment(to)}`
}

/** What the list says about one recording, below its name. */
export function recordingInWords({ from, length, bytes }: RecordingInfo): string {
  const lasts = length === null ? 'not ended' : formatDuration(length)
  return `${formatMoment(from)} · ${lasts} · ${formatSize(bytes)}`
}

/**
 * Where something was changed in a recording, as shares of its length from 0 to 1. What was in the
 * activity list before the recording began does not count.
 */
export function changesIn({ first, last, activity }: Recording): number[] {
  const length = last - first
  if (length <= 0) return []
  const later = activity.filter(({ seconds }) => seconds > first)
  return later.map(({ seconds }) => (seconds - first) / length)
}
