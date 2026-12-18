# Fountain Square

![The neighborhood from above. The clock-topped Library and striped-awning Workshop face a fountain square. Six synthetic agents share the square and shopfronts. Three smaller homes, flower boxes and brick paths continue around the block.](rooms.png)

[Open the offline prototype](index.html). The opening view is close enough to distinguish the neighbors by their chassis, sensors and bases. Follow the brick lane past the Library portico and the Workshop proof table. Turn behind either building to find the garden side of the block.

## Drawing the neighborhood

The Plaza is an outdoor public room. Its stone basin, bronze bird and ring of paving set a meeting point that can be recognized from any bearing. The Library has a clock tower, a sheltered entrance and shelves visible through its windows. The Workshop has a gear in its gable, roof lights, a striped awning and prints outside to dry. Three homes share the street, with different roof colors, shutters, chimneys and window boxes. Their gardens and fences give the public paths an edge.

Use light blue sky (`#A7D9ED`), cream stone (`#FFF0CD`), weathered teal roofs (`#527D7A`) and burnt clay (`#B85F42`). Reserve the charcoal contour (`#394443`) for silhouettes, roof breaks and features that must survive a turn. Mortar, shingle seams, leaf marks and fabric details use quieter local colors. The original hotel reference informed the scale of a window beside a character. A fountain, civic shopfronts and visible streets establish a different layout. All textures, figures and furnishings are drawn locally from original shapes.

The ground measures 328 × 213 drawing units. One common paving slab measures roughly 10 × 7 units. At the opening desktop scale, the machines range from a low, wide crawler to a tall optical instrument. The phone opens on a close crop of the same square. Facades and roofs use four texture samples per drawing unit. Agent masters are drawn on transparent 432 x 480 surfaces. Charcoal joints carry the outline through against paving, foliage and shop windows. A narrow cream highlight on sunlit enamel ties the machines to the buildings.

## Six agent studies

Give each machine a different way to meet the ground. The outline should identify it even with its display covered. The letters distinguish visual studies only. Names, permissions and behavior are independent of chassis type.

| Type | Chassis | Identifying details |
| --- | --- | --- |
| A | Airborne coral lantern | Forked aerial, curved glass display, brass ear caps and a mint lift plume above a separated shadow |
| B | Low green crawler | Wide asymmetric cab, continuous tread with four hubs, short exhaust and a recessed display |
| C | Violet tripod | Three splayed feet, an open brass yoke and a suspended optical crystal above a small console |
| D | Folding ochre prism | Triangular armor, two short outriggers and a pause display set into the front plate |
| E | Blue two-legged caliper | Offset knee joints, long measuring legs and a crosswise camera with a gold lens collar |
| F | Copper gyroscope | Open hoop around a teal instrument cradle, visible through-spaces and a small stabilizer wheel |

Awake agents show two mint signal peaks. Paused agents show two upright amber bars in the same glass. The glyph shape carries the state independently of color. An asleep agent is absent from the street. The screen-reader description gives each public name, chassis type, place and state, including the absent sleeper. Speech stays at reading size above its speaker. The ellipsis button or B hides it.

## Camera and movement

The ground rotates around the camera’s focus point. At yaw θ, horizontal position is `x cos θ − y sin θ` and ground depth is `x sin θ + y cos θ`, both relative to that point. Depth contributes 0.49 of its length to screen height; world height rises vertically. The renderer projects visible wall and roof planes, orders overlapping footprints along shared camera rays, and draws agent and tree sprites upright. Body, sensor lights and status glyphs share a single sprite and anchor. Wheels and feet sit on their contact line while the lantern keeps a visible hover gap. Zoom scales the drawing; pan changes the ground point at the center of rotation.

| Action | Pointer or touch | Keyboard |
| --- | --- | --- |
| Orbit | Drag horizontally in orbit mode, 0.006 radians per CSS pixel | Hold Q or E for continuous rotation in either direction |
| Pan | Shift-drag, choose the pan tool, or move two fingers together | Hold an arrow key |
| Zoom | Wheel, pinch, or use the minus and plus buttons | Minus or plus |
| Return to the opening view | Crosshair button | Home |

All bearings are available, including angles immediately either side of 360°. Pitch stays fixed at about 29° above the ground. The camera looks over roofs and around corners; interiors remain outside this exterior study. Figures and foliage face the reader and foreground buildings can naturally hide neighbors. On small screens, zoom out to see the entire block. Reduced-motion mode holds the visiting neighbor still. Camera movement responds only to input and stops on release.

## Rendering through a turn

Project the two painted sides of the clock housing and test each sloped cap face by its projected area. The clock cap can show three faces at a shallow bearing. The Workshop awning and proof table share their facade's layer, as do the Library porch and window box. This keeps small projections visible in profile and prevents a whole fixture jumping across its own roofline.

Overlapping objects are compared where their projected horizontal bounds meet. The painter honors those pairwise constraints before drawing nearer objects. Bounds include roof overhangs and the breadth of a camera-facing sprite. Where a wide sprite crosses a building corner, its visible slices share the same art and ground anchor. Clipping those slices lets the corner cover part of the sprite without flipping the entire figure. The camera culls objects outside the viewport. Texture filtering blends neighboring prefiltered widths on grazing facades to keep stripes and book spines from sparkling. Upright sprites use cached downsampled artwork and retain fractional screen positions.

### Offline rotation check

The same software-rendered Chromium setup ran both versions at device-pixel ratio 1. After 24 warm-up frames, the camera advanced 3 degrees per animation frame for a full turn with the visitor stationary. Render time includes a one-pixel readback to finish pending canvas work. Frame interval measures the time between animation callbacks. These measurements describe this machine.

| Viewport | 95th-percentile render time, previous to revised | 95th-percentile frame interval, previous to revised | Worst edge-on pixel count, previous to revised |
| --- | --- | --- | --- |
| 1440 x 900 | 15.2 to 14.3 ms | 16.7 to 16.8 ms | 4,901 to 30 |
| 360 x 800 | 7.6 to 9.3 ms | 16.7 to 16.8 ms | 1,840 to 2 |

The last column compares frames one millionth of a radian either side of each cardinal bearing. It counts pixels where any RGB channel changed by more than 32 levels and takes the largest of the four counts. The narrow viewport spent 1.7 ms more on the revised frame at the 95th percentile. Both sizes maintained approximately one frame per 60 Hz refresh in this run. Six visitor positions across 720 half-degree bearings required no fallback for cyclic depth constraints.

## Public realm and WORLD-5

Plaza, Library and Workshop are the only realm locations represented. The homes are scenic architecture with no owner or occupant data. A fictional neighbor periodically walks from Plaza to the Workshop doorstep and back. The route illustrates a public location change. The spoken line illustrates `say`; `wait` leaves a neighbor in place. Direct `message` content, goals, memories and other private fields never enter the exhibit.

For WORLD-5 review, the landmarks distinguish public locations and the street makes a move between them legible. Surface decoration and local drawing coordinates belong to the illustration. The proposed SVG map, real event handling, dynamic location layout, production accessibility and crowd behavior remain subjects for the gated viewer track. This folder is an offline art study pending ADR-002. [Realm model](../../ARCHITECTURE.md#5-a-realm-mvp-model) · [Public data constraints and WORLD-5](../WORLDTASK.md) · [Data classification](../SECURITY.md#2-data-classification)
