# Rendering

`tools/compose_reference.py` builds a room from `assets/` with every rule on this page. Its output is `design/previews/reference-3d.png` and `reference-pixel.png`. Use them to check the Rust renderer.

## Colours and type

`assets/tokens.json` has every colour, the accent colours and the font sizes.

Fonts in `assets/fonts/` are static TTFs (Latin characters only): Fredoka 400/500/600, Nunito 400/700, JetBrains Mono 400/700, Jersey 10, Lilex (regular, bold, italics) and IBM Plex Sans 400/600. Load them with `cx.text_system().add_fonts(...)`. The terminal uses `[terminal] font` (default Lilex 12, as herdr desktop), preferring a system `<font> Nerd Font` build when one is installed. All words in the window use IBM Plex Sans and code uses Lilex (D18); Fredoka, Nunito and JetBrains Mono stay bundled for `tools/compose_reference.py` and the prototype. Text inside the pixel room keeps Jersey 10.

## Evening and Night (D20)

Every colour that changes with the look is in `theme::Palette` (`EVENING`, `NIGHT`); painters read `theme::pal()`. Accent, account and state-dot colours, bubbles, the yellow selected label and `theme::INK` on them don't change.

- **Sky:** the office column is a vertical gradient `sky[0]` → `sky[1]`; the room canvas fades in `sky[2]` over its lower 55 %, and the waiting bar sits on `sky[2]`, so there is no seam.
- **Night sky:** 70 stars from a fixed seed (position as a share of the view, 0.8–2.2 px, brightness 0.35–0.95), each twinkling slowly by its own phase; still with reduced motion. A crescent moon (r 19) at 80 % across, 46 px down, in six faint glow rings.
- **Evening sky:** a low sun (r 38) at 16 % across, 78 % down, in ten faint haze rings; the room covers most of it.
- **3D room:** floor, walls, trim and slabs come from the palette. Rugs are the state colour mixed toward the floor by `rug_dim` (0.18 Evening, 0.55 Night). The `window` tile's glass, frame and shine are swapped to the sky's colours when loaded (`ImageKey::Window`); at night some glass pixels become 2×2 stars.
- **Pendant lamps (Night, 3D):** one per desk over room point (origin + 1.7, origin + 1.0), shade at z 3.5 with its cord 1.6 higher. On the rug: three warm ellipses (r 1.45 / 1.1 / 0.75, alpha 0.10–0.14, `LAMP_LIGHT`), drawn after the rug. The shade, glow, bulb and a faint cone of light are drawn after the desks and **before every agent**, so a lamp never hides a face or bubble.
- **Pixel room:** wall bands and floor checks come from the palette (`ImageKey::PixelRoom { night }`), and the window art's sky and city blues are recoloured (stars scattered in at night; lit windows stay yellow). At night each desk gets three warm rectangles on its rug and a pixel pendant (1-px cord, 7×2 shade, rim and bulb) at (cell + 46, cell + 4), under the agents and bubbles.
- **The floors building (D34):** walls 196 px wide, storeys 30 px with a 2 px slab between, a 6 px roof 8 px wider with a 22 px gear, a 14 px lobby with a 10 px door, a 4 px ground. 3D uses `wall_back`, `trim` and `trim_line` (the open storey is `trim`, with a 3 px `SELECTED` bar), IBM Plex Sans 600 at 12. Pixel uses `px_wall`, `px_wall_light` and `px_skirting`, 3 px sides, square corners, Jersey 10 at 18. Windows are 5×7, `LAMP_LIGHT` when lit.

## Tinting

Each desk and agent has an accent colour. The art is stored without it, in two files:

- `name.png`: the picture with the accent as black
- `name_tint.png`: grey. How much accent to add at each pixel

```
rgb_premultiplied = base.rgb * base.a + tint * accent
alpha             = base.a
```

Do this once when an agent first appears and cache the result by (style, avatar, account, mood, accent). GPUI's `RenderImage` holds many frames, so one animation is one `RenderImage`, and `Window::paint_image` takes a frame index. The pinned version expects **BGRA with straight alpha** (checked in M0), so store `rgb_premultiplied / alpha`. `crates/app/src/assets.rs` does this.

Accents by desk order: `#FFC93C #FF8CC0 #FFA04D #2DC4CA #9BD82E #4E90FF #FF6B6B #A98BFF`, then repeat. The second agent at a desk uses the partner colour in `tokens.json`.

Load sprites lazily. All 3D sheets at once would take about 100 MB of memory.

**One cache, emptied as you go** (`office/images.rs`). A 3D sheet is 4–5 MB decoded, and it is held twice: as bytes in `RenderImage` and as tiles in the GPU atlas. Each desk tints its own copy. So:
- The office and the panels share one cache (a GPUI `Global`). Faces in the panels use `ImageKey::Still`, the first frame only, because they never animate.
- A picture not drawn for 3 minutes goes, with `App::drop_image` so its atlas tiles go too. Before that, everyone who used the cache is asked to redraw (the office is a cached view and can keep showing a picture without asking for it), and only what still wasn't asked for goes on the next sweep. While nothing draws (the window is hidden), nothing goes.
- Pictures are decoded on one thread of their own, `images`. On the executor's 22 workers each decode landed in another malloc arena, and the freed space was never given back.

## Sprites

`assets/manifest.json` lists every animation with its frame count and speed. File name: `<avatar>_<account>_<mood>.png`, frames left to right. The account part is the outfit (D27): `claude` is casual, `cwork` the tie, whatever the accounts in `config.toml` are called.

| | 3D | Pixel |
|---|---|---|
| Frame | 200×250 | 28×34 |
| Shown at | 100 wide in room units | 3 room units per pixel |
| Foot point in the frame | (100, 240) | bottom edge |

## 3D room

Room coordinates: `x` runs down-right, `y` runs down-left, `z` is up.

```
screen_x = (x - y) * 48.5
screen_y = (x + y) * 28 - z * 56
```

- Cell size `P = 3.2`. A grid of `c × r` cells has a floor of `nx = c*P + 0.6` by `ny = r*P + 0.6`.
- Cell (0,0), the back corner, is the coffee corner. Desk `i` sits in cell `((i+1) % c, (i+1) / c)`.
- A desk's origin is `(0.4 + col*P, 0.4 + row*P)`. Its agent stands at origin + `(0.95, 1.78)`.

**Polygons**, drawn with GPUI paths:

| What | Points | Colour |
|---|---|---|
| Slab, left and right | floor edge from z 0 to z −0.28 | `#ADA8B8`, `#C7C1D3` |
| Floor | (0,0) (nx,0) (nx,ny) (0,ny) | `#E2F3EF` |
| Walls, left (x=0) and right (y=0) | z 0 to 2.2 | `#F3EEFA`, `#FBF8FF` |
| Wall top | 0.18 thick, outside | `#FFFFFF`, 1 px `#D9D2E6` outline |
| Desk floor | desk origin + (0.1, 0.1) to (2.75, 2.75) | by state, see SPEC §6 |
| Selected outline | same shape | `#2B2340`, 4 wide |

**Tiles** in `assets/tiles/3d/` are drawn at 2× size. `origin` in the manifest is where room point (0,0) sits inside the picture, in 1× units.

- `desk0–2`: three variants, by desk number. `desk_chair_tint` gets the accent, `desk_screen_tint` the screen colour.
- `window`: one for each row after the first, moved by `(-i*P*48.5, i*P*28)`.
- `wave_screen` always, `sticky_notes` from 3 columns, `picture` at 4 columns.
- `plant` at room points `(nx-0.5, 0.5)` and `(0.5, ny-0.5)`.

**Draw order:** slabs, floor, walls, wall art, coffee corner, plants, then desks by `col + row`, then agents by `col + row`, then labels and bubbles. Agents always come after all desks.

**Fit:** scale = min(1.3, width / ((nx+ny)*48.5 + 40), height / ((nx+ny)*28 + 150 + 34 × floors below)), centred. "Zoom to desk" is 2.1× around the selected desk. Upper floors show up to two slabs below, 34 apart.

**Two agents** at one desk are 94 wide. Their top-left corners, measured from the single agent's foot point, are (−88, −112) and (20, −58).

## Pixel room

One art pixel is 3 room units. All numbers here are art pixels.

- A cell is 72×50. The wall is 36 high, and rows start at y = 37. Cells are numbered as in 3D, in `c` columns, and the coffee corner is the first.
- Rows = ceil((desks + 1) / c): the coffee corner takes a cell. There is no "add project" tile; the header's **Add project** button does that (D23).
- Desk floor: 64×38 at (4, 7), corners cut. Agent: top-left at (10, −3). With two agents: x 6 and 38. Label: centred at y 40.
- Wall above the first column: part of `coffee_corner`. Then, repeating: `wall_window`, `wall_screen`, `wall_door`. With only 2 columns, use `wall_screen`.
- Wall colours: `#DCD2F2`, a `#F6F1FF` line at the top, and a `#B9ABDD` skirting board at y 31–35. Floor: 8×8 checks in `#DDF1EC` and `#D0EAE3`.

**Sharp pixels:** from room scale 1 up, use steps of one third, so every art pixel covers a whole number of screen pixels at 100% display scaling. Allow for the display's scale factor. Enlarge the art with nearest-neighbour in Rust to the final size and cache that, because the GPU blurs enlarged images.

**Auto columns:** try 2 to 6 and take the one where the whole room shows biggest. If even the best is under 0.75×, use `width / 190` columns, clamped to 2–6, and scroll.

## Labels and bubbles

Text is drawn by GPUI, never baked into pictures. In 3D it scales with the room: labels are IBM Plex Sans 600 at 13, number badges at 11, bubbles at 14, sized like the terminal side (D18; the design's Fredoka 20/22 was too big next to it). Bubbles keep the design's bottom edge. In pixel, labels are Jersey 10 at 21 and bubbles at 24, with square 3 px borders. Long names get an ellipsis.

## Motion that isn't in the sprites

- An agent arriving drops in from 40 px above, in 0.5 s (pixel: five steps in 0.4 s).
- Bubbles bob 7 px every 1.4 s.
- Working: `{ }`, `>_` and `+1` float up 52 px and fade, one second apart, 3 s each.
- If the user prefers reduced motion, show the first frame and no floating symbols. Add a switch in `config.toml` (`motion = "reduced"`), because Hyprland has no such setting.

## Office life (D32)

Idle agents (one agent at the desk, folder present) leave after 20–60 s and stay 30–90 s. `model::life` decides who goes where and keeps time; `office/life.rs` draws. Away agents are drawn after all seated ones, back to front by their own depth; the hit area follows them; the desk label stays and adds the activity in a lighter weight ("kite **Coffee**"; pixel keeps one style).

| Activity | Spots | 3D (room points) | Pixel (art pixels, box top-left) |
|---|---|---|---|
| Coffee | 2 | (2.15, 1.25), (2.15, 2.05) | (28, 22), (46, 22) |
| Nap | 1 | the sofa, (1.16, 2.66) | lying box at (8, 64) |
| Water | 2 | beside the plants: (nx−0.45, 1.9), (1.9, ny−0.45) | none |
| Chat | 2 (a pair) | the free cell's front corner, facing: (+1.6, +2.9), (+2.8, +1.7) | lounge (+4, +4), (+38, +4) |
| Game | 2 | the free cell, back: (+0.9, +1.0), (+2.1, +1.0) | lounge, the chat's spots |

**Free cell.** In 3D, Chat and Game need a free cell; while life is on it has no dashed add tile (Add project is in the header). Pixel keeps one more cell than the desks need (the lounge), which holds a chat or a game, not both.

**Walking.** Agents walk the lanes between desk floors, never across a desk. 3D lanes: `k·P + 0.225` in x and y (rugs cover origin + 0.1…2.75). Pixel lanes: feet at `37 + 50k + 1` (the gap under a row) and on the column lines `72k`. A route steps out to the row lane in front of the desk, follows it to an inner column lane, follows that to the lane the spot is entered from (Coffee from column lane 1, Nap from row lane 1, Water from the wall lanes, Chat and Game from the row lane in front of the free cell), then steps in. Speed 3 room units/s (3D) or 65 art px/s (pixel), at least 1 s a trip; going back takes 0.7 of the way walked. A walker passing behind a desk gets that desk tile, its lamp and its seated agents drawn again over it.

**Pictures.** The `rest` mood is idle without the mug (closed eyes, hands empty). Walking out, napping, watering and gaming use `rest`; Coffee and Chat use `idle` (with the mug) once they have got there, and keep it on the way back. The nap turns `rest` 60° clockwise (3D, on a 330 × 330 canvas; `ImageKey::Sheet { lying }`) or 90° (pixel). Props are tiny bitmaps in `office/life.rs` (can, console; its screen flips colour every 0.4 s). The sleeper gets "z z z" in the text colour (20 / 15 / 11, floating 8 and fading over 2.4 s); each chatter a white pill with three dots, the two taking turns over 2.6 s.

## Adding an avatar

1. Draw it in `design/prototype/project/Agent.dc.html` and `PixelAgent.dc.html`: four moods plus `rest` (idle without the mug, for office life), both accounts, original design.
2. Run `python3 tools/export_sprites.py <name>`.
3. Add it to the avatar list in `crates/model`.
