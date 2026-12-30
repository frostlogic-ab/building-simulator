/** The parts of a person that can have a colour of their own. */
export const PARTS = ['skin', 'hair', 'top', 'legs', 'shoes'] as const
export type Part = (typeof PARTS)[number]

type Outfit = Readonly<Record<Part, number>>

const SHOES = 0x22262a

/** The clothes of whoever cooks. It is the first outfit, and nobody else wears it. */
export const COOK = 0

/** What people wear. The clothes are from the 3D design. */
export const OUTFITS: readonly Outfit[] = [
  { skin: 0xd9a98a, hair: 0x3a2a20, top: 0xf2f1ec, legs: 0x39434d, shoes: SHOES },
  { skin: 0xd9a98a, hair: 0x3a2a20, top: 0x36506b, legs: 0x22272d, shoes: SHOES },
  { skin: 0xe3b897, hair: 0xc9a15f, top: 0xb5562f, legs: 0x2b3440, shoes: SHOES },
  { skin: 0x8a5a3c, hair: 0x1c1613, top: 0xe9e2d3, legs: 0x39434d, shoes: 0x6b4a34 },
  { skin: 0xd9a98a, hair: 0x8a5a33, top: 0x5f7a63, legs: 0x1f252b, shoes: SHOES },
  { skin: 0xe3b897, hair: 0xd8c39a, top: 0x22282f, legs: 0x6b5b4c, shoes: SHOES },
  { skin: 0xb98058, hair: 0x241c18, top: 0xd09a45, legs: 0x2b3440, shoes: 0xe4e4e0 },
  { skin: 0xe3b897, hair: 0x9a9a98, top: 0x8f9aa3, legs: 0x22272d, shoes: 0x6b4a34 },
]

/** What the person with this number wears. It is always the same. */
export const outfitOf = (index: number): number => 1 + ((index * 5) % (OUTFITS.length - 1))
