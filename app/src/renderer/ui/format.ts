/** A number for people, with a real minus sign and never "−0". */
export function formatNumber(value: number, decimals = 0): string {
  const text = value.toFixed(decimals)
  return Number(text) === 0 ? text.replace('-', '') : text.replace('-', '−')
}

/** An electric power in kW. A small one is in W. */
export const formatPower = (kilowatts: number): string =>
  Math.abs(kilowatts) < 0.1
    ? `${formatNumber(kilowatts * 1000)} W`
    : `${formatNumber(kilowatts, 1)} kW`

export const formatTemperature = (celsius: number): string => `${formatNumber(celsius, 1)} °C`
