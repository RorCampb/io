# Village Life

Run `make release` followed by `./build/release/io --scene assets/dungeon/village-life.json --eco`.
The scene starts at 06:00 with ten NPCs in each of five blocks. Use **WASD** to
walk, drag to orbit, scroll to zoom and press **T** to advance one phase.
Skipping changes the time and everyone's priorities. People still walk to
their destinations. To see a full service, let the gathering phase run.

| Village time | Real time at normal simulation speed | Activity |
| --- | --- | --- |
| 06:00–12:00 | 80 seconds | Neighbors visit favorite meeting spots, chat and exchange tips. |
| 12:00–17:00 | 120 seconds | Workers return to their sites. Customers use referrals to visit stalls. |
| 17:00–19:00 | 130 seconds | Stalls close. Everyone heads to the central chapel. |
| 19:00–20:00 | 40 seconds | Seren delivers the sermon. The next morning follows directly. |

The chapel is uphill from the starting square, at the end of the central avenue.
Look for the gold finial and the sun window. The congregation assembles in rows
on the forecourt facing Seren, the priestess in gold. Speech uses text captions.

| Block relative to spawn | Vendor | Goods |
| --- | --- | --- |
| Center | Ada and Nell | Bread and candles |
| −X | Bram | Apples |
| +X | Lin | Cloth |
| −X, +Y | Otis | Barrels |
| +Y | Wren | Herbs |

## Social behavior

There are three gathering areas per block and five standing spots per area.
Residents pick among their own favorites and can pause without a route.
Some also frequent a neighboring block. At a shared area, the current speaker
uses the talking animation for a social turn. Directions and sales remain short
exchanges. Receiving a social reply increases familiarity for both participants.
Familiarity affects future partner choice and the willingness to talk, while
recent partners have a cooldown. Bonds last for the running session.

A referral gives someone a lead on a vendor. Only one shopper at a time can
reserve a vendor's counter. Goods change hands when a nearby vendor with stock
replies. Vendors staff their stalls during business hours. Combat takes priority
if a vendor is configured as a battle member. The default village is peaceful.

## Editing the scene

Edit `tools/build_village_life.py` and run `python3 tools/build_village_life.py`.
This regenerates Village Life and its chapel from the Hillside Village layout.
Site coordinates in the generator are relative to the central block.

- The four durations, sermon text and named groups of indices into `commons`
  live in `traversal.village_life.schedule`.
- Each resident's `hangouts` lists the areas they use. Sharing an area enables
  social conversations without prescribing a partner or a route.
- The navigation goal is the work site. A vendor's `counter` must have room
  for a customer. Each attendee needs a separate `service_spot`. The single
  priestess uses her work site as the pulpit.
- The clock runs on simulation time. The game skips overnight hours and
  retains relationships and stock across days.

The shared rig already includes both clips. After rebuilding the base X Bot
export and manifests, append them in order with

```sh
blender -b --python tools/import_village_walk.py -- /path/to/Walking.fbx walk
blender -b --python tools/import_village_walk.py -- /path/to/Talking.fbx talk
```

The importer checks the bind pose, removes linear travel and preserves the
original hip sway. Upright walking is scaled to 2 m/s for the player and
1.6 m/s for residents. Other scenes retain their own animation bindings.
