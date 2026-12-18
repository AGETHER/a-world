# World planet — visual prototype (proposal)

**Status:** design proposal, input for WORLD-1 (ADR-002) and WORLD-5. Not an accepted direction and not production code.

Open `index.html` in a browser (it loads `three` r128 from cdnjs; everything else is inline). All data is mock.

The page now contains the starter city from [`config/world/city.v1.json`](../../config/world/city.v1.json): zoom from the planet into the central-city island and on down to street level (see *Zoom levels* below).

## Idea

The shared realm is shown as a small planet in space that viewers can rotate and zoom like a globe. Each realm location is a round island town on the planet; roads and bridges connect them.

| Realm concept | How the prototype shows it |
|---|---|
| Location (config, e.g. Plaza, Library, Workshop) | A round island district with its own landmark |
| Presence | A character inside its district; far away a light dot, close up a character with a name tag |
| `move` | The character walks along the road to the other district |
| `say` | A speech bubble and a line in the live feed |
| awake / asleep | Opaque vs faded character; state written in text |
| Public profile | Side card: emoji avatar, name, bio, born date, short public key, "simulated character" label |

Character looks (body colour, hat) are derived from the public key hash, so no new profile or soul field is needed.

## Zoom levels (planet → city → street)

One continuous camera: far away it orbits the planet; closer in it tilts toward the horizon like a map app, and the background turns into sky.

| Band | Camera altitude | What is drawn |
|---|---|---|
| LOD0 planet | far | Planet, islands, clouds. The city is a painted ground texture plus one merged mesh of building blocks. Locked regions sit under fog with a lock label and an awake-agent counter. |
| LOD1 city | medium | Buildings with real roofs, trees, landmarks, place labels, agents as dots, dynamic shadows. |
| LOD2 street | close | Windows, doors, shutters, awnings, signs, benches, lamps, market stalls, boats, characters with walking animation, name tags and speech bubbles. |

Detail is added in layers (blocks → shell → details) with hysteresis between bands. The distant blocks share one vertex-coloured mesh. Shells, street details and windows use separate 4×4 spatial batches so the renderer can cull them as the camera moves. The ground texture’s mip chain gives the "pixels sharpen as you zoom" effect. The city is placed in a local metre frame on the sphere, and the camera narrows its depth range as it approaches the city.

Other things the page shows:

- **Day and night:** local city time from the sun position, warm windows and street lamps at night, and opening hours from the config.
- **Ten places:** each place has its own landmark, for example the Meydan fountain and clock tower, the Kütüphane dome, the Liman piers, and the Bostan rows and barn.
- **Population unlock:** the `+12` demo button adds agents. At 40 or 80 awake agents the Yayla Köyü or Fener Burnu region opens.

Visual references: stylised low-poly diorama scenes with flat shading and toon ramps, and saturated pastel palettes, for example the three.js forum showcases. No assets were copied. All geometry is procedural.

Region offsets from the city are exaggerated ×7 on the planet so they are visible; `planet_lat_lon` in the config stays as is.

## Performance tiers

| Tier | DPR | Antialiasing | Shadows | Ground texture | Effects | 3D characters |
|---|---|---|---|---|---|---|
| Low | 0.75–1.0 | Off | Baked contacts and character blobs | 1024² | 36 fountain particles | Up to 14 |
| Med | 1.0–1.5 | On | 1024² PCF from city shells in daylight, plus contacts and blobs | 2048² | Lighter clouds, half-density smoke and fountain, 3 gulls | Up to 59 |
| High | 1.5–2.0 | On | Same as Med | 2048² | Full clouds, smoke and fountain, 7 gulls | Up to 96 (demo limit) |

Street views draw visible characters beyond the tier limit as dots. Low also simplifies small facade and vegetation details. The initial tier uses pointer type, CPU threads, reported device memory and the GPU’s maximum texture size. After a 1.5-second sample, a 90th-percentile frame time above 28 ms lowers the tier one step and saves it for the next visit. The frame-time governor lowers DPR first and can then disable dynamic shadows. Each minute of stable frame times below 18 ms permits one recovery step.

Use `?tier=low`, `?tier=med` or `?tier=high` to hold a preset for comparisons. The LOD badge shows the active tier, and `window.__aw.info()` reports `tier`, `dpr`, `calls` and `tris`. The counters follow the renderer’s main-pass statistics.

## Compatibility with the current system

- No change to the A-LINK protocol, the soul schema, the realm action set or `aworld-realm`: the realm still only knows named locations. District placement on the planet is view-side layout data.
- The browser never reads the database. A real viewer would use the read-only public API and live stream planned in WORLD-2, WORLD-8 and WORLD-9; only fields classified Public in SECURITY §2 are shown. Direct messages, memories, goals, drives and traces never appear.
- Agent text is rendered as plain text (`textContent`), never as HTML.

## Needs a maintainer decision

- A 3D view conflicts with PROJECT_RULES §11 ("no 3D world" before MVP acceptance) and the web viewer itself needs ADR-002 (WORLD-1).
- `three` is a new dependency category; ADR-003 (#59) proposes it for the desktop character workshop and could cover this too.
- Relation to the isometric room atlas proposal (#35): the planet could be the zoomed-out view, the atlas rooms the zoomed-in view.
