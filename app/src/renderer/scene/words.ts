import { CanvasTexture, SRGBColorSpace, type Texture } from 'three/webgpu'

/** The size of one board in the picture with all of them, in pixels. It is four times as wide as high. */
const [WIDTH, HEIGHT] = [512, 128]
const [COLUMNS, ROWS] = [4, 16]
/** The size of the letters, when the words are short. */
const LETTERS = 104
/** What a board and its letters look like. From the 3D design. */
const [BOARD, INK] = ['#22313a', '#f6f2e8']
const FONT = '"Familjen Grotesk", sans-serif'

/** Where a board is in the picture, as texture coordinates. */
export interface Cell {
  readonly left: number
  readonly right: number
  readonly bottom: number
  readonly top: number
}

/** The words that are drawn, in the order of their places. */
const words: string[] = []
/**
 * The next place to use. When all are taken, it begins again at the first one. The core allows no
 * more signs than there is room for.
 */
let next = 0
let drawing: { context: CanvasRenderingContext2D; texture: CanvasTexture } | null = null

/** Makes room for the words of another building. The signs of the one before must be gone. */
export function forgetWords(): void {
  words.length = 0
  next = 0
}

/**
 * The place of these words in the picture that all signs share. They are drawn there when nobody has
 * asked for them before.
 */
export function cellFor(text: string): Cell {
  let index = words.indexOf(text)
  if (index < 0) {
    index = next
    next = (next + 1) % (COLUMNS * ROWS)
    words[index] = text
    draw(index)
  }
  const [column, row] = [index % COLUMNS, Math.floor(index / COLUMNS)]
  return {
    left: column / COLUMNS,
    right: (column + 1) / COLUMNS,
    bottom: 1 - (row + 1) / ROWS,
    top: 1 - row / ROWS,
  }
}

/** The picture with all words. Every sign has a part of it. */
export function wordsTexture(): Texture {
  if (drawing) return drawing.texture
  const canvas = document.createElement('canvas')
  canvas.width = WIDTH * COLUMNS
  canvas.height = HEIGHT * ROWS
  const context = canvas.getContext('2d')
  if (!context) throw new Error('This computer cannot draw the signs')
  const texture = new CanvasTexture(canvas)
  texture.colorSpace = SRGBColorSpace
  texture.anisotropy = 8
  drawing = { context, texture }
  const drawAll = () => {
    words.forEach((_, index) => {
      draw(index)
    })
  }
  drawAll()
  // Until the font is there, the letters are those of another one.
  void document.fonts.load(`600 ${String(LETTERS)}px ${FONT}`).then(drawAll)
  return texture
}

function draw(index: number): void {
  const text = words[index]
  if (!drawing || text === undefined) return
  const { context, texture } = drawing
  const [x, y] = [(index % COLUMNS) * WIDTH, Math.floor(index / COLUMNS) * HEIGHT]
  context.fillStyle = BOARD
  context.fillRect(x, y, WIDTH, HEIGHT)
  context.fillStyle = INK
  context.textAlign = 'center'
  context.textBaseline = 'middle'
  const write = (size: number) => {
    context.font = `600 ${String(size)}px ${FONT}`
  }
  write(LETTERS)
  const width = context.measureText(text).width
  if (width > WIDTH * 0.9) write((LETTERS * WIDTH * 0.9) / width)
  context.fillText(text, x + WIDTH / 2, y + HEIGHT * 0.53)
  texture.needsUpdate = true
}
