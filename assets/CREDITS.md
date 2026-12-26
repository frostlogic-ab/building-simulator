# Credits and licences

Everything in this folder may be used in the program and in marketing videos. The weather must be credited wherever it is used, with the text [below](#weather). `node scripts/check-assets.mjs` checks that every file here has a row in the table.

- **What:** the name, and the path of each file from this folder in backticks, such as `` Brushed Concrete: `textures/concrete-colour.jpg`, `textures/concrete-normal.jpg` ``.
- **Licence:** `CC0 1.0`, `OFL 1.1` (only for fonts, with their licence file) or `Own work`. Files in `weather/` can also have `CC BY 4.0`, when their credit text is on this page. Nothing else is accepted.
- **Source:** the web page it comes from. For our own work, who made it or how.

| What | Used for | Licence | Source |
|---|---|---|---|
| Familjen Grotesk: `fonts/familjen-grotesk-latin-wght-normal.woff2`, `fonts/familjen-grotesk-latin-ext-wght-normal.woff2`, `fonts/OFL.txt` | Typeface of the app | OFL 1.1 | https://github.com/Familjen-Sthlm/Familjen-Grotesk |
| Laminate Floor 02: `textures/oak-colour.jpg`, `textures/oak-normal.jpg` | Wood floors | CC0 1.0 | https://polyhaven.com/a/laminate_floor_02 |
| Brushed Concrete: `textures/concrete-colour.jpg`, `textures/concrete-normal.jpg` | Concrete and smooth concrete floors | CC0 1.0 | https://polyhaven.com/a/brushed_concrete |
| Yellow Brick: `textures/brick-colour.jpg`, `textures/brick-normal.jpg` | Brick walls | CC0 1.0 | https://polyhaven.com/a/yellow_brick |
| Raw Plank Wall: `textures/plank-colour.jpg`, `textures/plank-normal.jpg` | Wood panels | CC0 1.0 | https://polyhaven.com/a/raw_plank_wall |
| Snow 02: `textures/snow-colour.jpg`, `textures/snow-normal.jpg` | Snow | CC0 1.0 | https://polyhaven.com/a/snow_02 |
| Excavated Soil Wall: `textures/soil-colour.jpg`, `textures/soil-normal.jpg` | Ground that is cut open | CC0 1.0 | https://polyhaven.com/a/excavated_soil_wall |
| Rock Face 03: `textures/rock-colour.jpg`, `textures/rock-normal.jpg` | Rock that is cut open | CC0 1.0 | https://polyhaven.com/a/rock_face_03 |
| Weather in Stockholm in 2019: `weather/stockholm-2019.csv` | Outdoor temperature, humidity, wind, sun, rain and snow | CC BY 4.0 SE | https://opendata.smhi.se, with `scripts/fetch-weather.mjs` |

The textures are from Poly Haven, scaled down for the 3D design.

## In an exported video

All that is in a video from the app is cleared for marketing:

- **Textures and the typeface** are those in the table. CC0 1.0 and OFL 1.1 ask for no credit in a video.
- **The building, its surroundings, the people and the equipment** are drawn by the program. They are own work.
- **The text of the weather** is at the bottom of each video with real weather, also without captions. Do not cut it off, or put it in the description.
- **There is no sound.**

## Weather

The app shows this text next to the real weather. A video with real weather must have it too, for example in its description. It is the same as in the file, which the check compares.

> Weather data from SMHI, CC BY 4.0 SE: temperature and humidity at Stockholm-Observatoriekullen A, wind at Stockholm-Bromma Flygplats, precipitation at Tullinge, and sun from the STRÅNG model, 2019. Changed: the hours are in Swedish standard time, and missing ones are filled in. STRÅNG data used here are from the Swedish Meteorological and Hydrological Institute (SMHI), and were produced with support from the Swedish Radiation Protection Authority and the Swedish Environmental Agency.

- **The licence** is that of all open data from SMHI: https://www.smhi.se/data/om-smhis-data/villkor-for-anvandning, read on 2026-12-24. It asks to name SMHI and to say what was changed.
- **The last sentence** is what SMHI asks of those who use its model for solar radiation: https://strang.smhi.se/extraction/, read on 2026-12-24.
