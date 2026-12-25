import latinExt from '../../../../assets/fonts/familjen-grotesk-latin-ext-wght-normal.woff2?inline'
import latin from '../../../../assets/fonts/familjen-grotesk-latin-wght-normal.woff2?inline'
import { FILM_LAYOUT, type PictureSize } from '../scene/stage'
import labels from '../ui/labels.css?raw'
import picture from './picture.css?raw'

/**
 * What the styles below expect of a page. An image cannot read the styles or the font of the app, so
 * it has its own. The first font has only what is not in the second one.
 */
const PAGE = `
@font-face {
  font-family: 'Film';
  font-weight: 400 700;
  src: url('${latin}') format('woff2');
}
@font-face {
  font-family: 'Film more';
  font-weight: 400 700;
  src: url('${latinExt}') format('woff2');
}
* { box-sizing: border-box; margin: 0; }
[hidden] { display: none !important; }
button { border: 0; color: inherit; font: inherit; text-align: left; }
.filming {
  position: relative;
  width: ${String(FILM_LAYOUT.width)}px;
  height: ${String(FILM_LAYOUT.height)}px;
  color: #edf2f6;
  font: 500 13px/1.4 'Film', 'Film more', sans-serif;
  -webkit-font-smoothing: antialiased;
}`

/**
 * What is written in the picture of the film view, as an image: captions, the speed and the names of
 * the rooms. The browser itself draws it from the same elements and styles, so a video looks like the
 * film view, at any resolution.
 */
export class Overlay {
  readonly #elements: () => readonly Element[]
  #key = ''
  #image = new Image()

  /** The elements must be laid out for a page of `FILM_LAYOUT`. */
  constructor(elements: () => readonly Element[]) {
    this.#elements = elements
  }

  /** The image now. It is only made again when something in it has changed. */
  async image({ width, height }: PictureSize): Promise<HTMLImageElement> {
    const serializer = new XMLSerializer()
    const inside = this.#elements().map((it) => serializer.serializeToString(it))
    const key = [width, height, ...inside].join('\n')
    if (key === this.#key) return this.#image
    const image = new Image()
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(
      `<svg xmlns="http://www.w3.org/2000/svg" width="${String(width)}" height="${String(height)}"` +
        ` viewBox="0 0 ${String(FILM_LAYOUT.width)} ${String(FILM_LAYOUT.height)}">` +
        '<foreignObject width="100%" height="100%">' +
        '<div xmlns="http://www.w3.org/1999/xhtml" class="filming">' +
        `<style><![CDATA[${PAGE}${labels}${picture}]]></style>${inside.join('')}</div>` +
        '</foreignObject></svg>',
    )}`
    await image.decode()
    this.#key = key
    this.#image = image
    return image
  }
}
