/** A number for people, with a real minus sign and never "−0". */
export function formatNumber(value: number, decimals = 0): string {
  const text = value.toFixed(decimals)
  return Number(text) === 0 ? text.replace('-', '') : text.replace('-', '−')
}

export const formatTemperature = (celsius: number): string => `${formatNumber(celsius, 1)} °C`
