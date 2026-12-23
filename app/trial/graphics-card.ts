/**
 * The name of the graphics card in what Chromium reports, for example
 * "ANGLE (NVIDIA, NVIDIA GeForce RTX 5070 Ti (0x00002C05) Direct3D11 vs_5_0 ps_5_0, D3D11-32.0.16.2147)"
 * or "ANGLE (Apple, ANGLE Metal Renderer: Apple M3 Pro, Version 15.1)".
 */
export function graphicsCardName(reported: string): string {
  const [, details] = /^ANGLE \([^,]+, (.+), [^,]*\)$/.exec(reported) ?? []
  if (!details) return reported
  return details
    .replace(/^ANGLE \w+ Renderer: /, '')
    .replace(/ \(0x[0-9A-Fa-f]+\).*$/, '')
    .replace(/ Direct3D.*$/, '')
}
