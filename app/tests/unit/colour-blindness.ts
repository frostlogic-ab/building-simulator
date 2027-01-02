import type { Color } from 'three/webgpu'

/** A colour in Oklab. */
type Seen = [lightness: number, a: number, b: number]

/** How the three forms of colour blindness see linear colours. Machado and others, 2009. */
export const EYES = {
  'red-blind': [
    0.152286, 1.052583, -0.204868, 0.114503, 0.786281, 0.099216, -0.003882, -0.048116, 1.051998,
  ],
  'green-blind': [
    0.367322, 0.860646, -0.227968, 0.280085, 0.672501, 0.047413, -0.01182, 0.04294, 0.968881,
  ],
  'blue-blind': [
    1.255528, -0.076749, -0.178779, -0.078411, 0.930809, 0.147602, 0.004733, 0.691367, 0.3039,
  ],
} as const

/** A colour in Oklab, where equal distances look equally large. */
function oklab({ r, g, b }: Record<'r' | 'g' | 'b', number>): Seen {
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ]
}

const clamp01 = (value: number) => Math.min(1, Math.max(0, value))

/** How someone with such eyes sees a colour. */
export function seenBy(eye: keyof typeof EYES, { r, g, b }: Color): Seen {
  const m = EYES[eye]
  const row = (i: number) => clamp01((m[i] ?? 0) * r + (m[i + 1] ?? 0) * g + (m[i + 2] ?? 0) * b)
  return oklab({ r: row(0), g: row(3), b: row(6) })
}

/** How different two colours look. About 0.02 can just be seen side by side. */
export const distance = (a: Seen, b: Seen): number =>
  Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2])
