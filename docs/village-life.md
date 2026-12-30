# Village Life

Run `make release` followed by `./build/release/io --scene assets/dungeon/village-life.json --eco`.
The scene starts at 06:00 with ten NPCs in each of five blocks. Use **WASD** to
walk, drag to orbit, scroll to zoom and press **T** to advance one phase.
Each press changes the time and everyone's priorities. People still walk
to their destinations. Press **T** four times from startup to see people
go home, then let them arrive before advancing to night.

| Village time | Real time at normal simulation speed | Activity |
| --- | --- | --- |
| 06:00–12:00 | 145 seconds | Neighbors visit favorite meeting spots, chat and exchange tips. |
| 12:00–17:00 | 120 seconds | Workers return to their sites. Customers use referrals to visit stalls. |
| 17:00–19:00 | 150 seconds | Stalls close. Residents decide whether to attend the sermon. |
| 19:00–20:00 | 40 seconds | Seren and Mira give separate sermons. |
| 20:00–22:00 | 200 seconds | Everyone heads home, sits at their table and can talk with housemates. |
| 22:00–06:00 | 65 seconds | Residents walk to their beds and sleep. The day changes at 06:00. |

The player starts on the market lane at (288, 214). Walk west along the
lane to the house at (264, 214). All ten houses have open arches, beds,
tables, benches and lit fireplaces. The stone arches, walls and columns come
from the textured sandstone kit. Walking through a doorway keeps the same
world and camera. Zoom in for a closer view under the roof.

The Ember church is centered at (288, 244). Seren wears gold. Tide is one
block west at (224, 244). Mira wears blue. Each temple has its own service,
speaker and 48 places. The seating rows are passable scenery so residents
can reach their assigned places. Attendees use one of the two seated loops
during the gathering and sermon. The priestesses stand at the front.

Only the speaker's name and line appear during nearby conversations.
The top-right readout shows presented frames and completed updates per second.
Both targets are 144 in this scene. Use `--max-fps 60 --tick-hz 60` with
`--eco` for a cooler session.

Each block has two houses with five people each. A resident's `home`
specifies the household name, seat, table facing point, porch, aisle, chair approach,
bed and foot of the bed. Seat tops and mattresses accept the resident's
standing navigation footprint. Headboards, tables and fireplaces block movement.
The loaded simulation approaches seats from behind and beds from the foot.
The unloaded simulation estimates the trip directly to the assigned spot.
Supper uses the existing conversation and memory graphs. The same household,
arrival, visibility, distance, cooldown and mutual willingness checks apply.
Sleep ends conversation until morning.

## Run a week

From the repository root, run `python3 tools/village_week.py 7` and open
`build/village-week.html`. The command also saves `build/village-week.json`.
Use `--output build/experiment-2` to keep trials separate. Use
`--replay build/village-week.json` to rebuild the viewer from a recorded run.

The runner starts a fresh village, advances every configured simulation tick without
rendering or sleeping, and runs navigation inline for repeatability. It uses the
same village code, physical walks, collisions and social decisions as the live
scene. Background planning in the interactive scene can change encounter
timing. Pressing T skips time and therefore skips opportunities for interaction.
Beliefs persist across in-session days. The journal records a run for analysis,
and does not restore game state.

The faith summary excludes both priestesses from counts. Pick a resident to see
daily scores, attendance and the actual dialogue and score changes behind
each outcome. The runner records a decision, hearing any part of a service,
and earning half-service credit separately. The Python tool checks that
replaying every journal entry exactly reproduces the daily scores.

## Compare loaded and unloaded settlements

Run `python3 tools/village_week.py 7 --compare --output build/village-comparison`
to build once and run the two modes serially. Open
`build/village-comparison.html` for the paired results. Each mode also gets a
standalone HTML viewer and a JSON journal. For an abstract run alone use
`python3 tools/village_week.py 7 --unloaded --output build/away`.

Both paths use the scene's item IDs, initial locations, jobs, temple settings
and random seeds. They call the same social update, conversation and recall
graphs, work, trade and attendance rules. The loaded path uses inline
navigation at the scene rate (144 Hz by default) with physics and no rendering. The unloaded path reads
scene configuration and drops it after binding, without opening asset packages
or building models, a physics world, navigation state or animation controllers.

- [Timeline](../crates/io-game/src/timeline.rs) orders keyed deadlines. Rescheduling
  or cancelling a key immediately removes its previous deadline. The host
  supplies simulation time. An arrival at a phase boundary is applied first.
- [Presence and travel](../crates/io-world/src/presence.rs) provide physical
  visibility or logical space membership and a time-sampled trip between anchors.
- [UnloadedVillage](../crates/io-playground/src/life/unloaded.rs) gives each
  settlement an independent clock, a recurring one-second social pass, a phase
  boundary and at most one pending arrival per actor. It estimates travel with
  straight-line distance and each actor's authored walking speed. Range and
  hangout requirements apply. Roads and markets share an open space while
  active congregations each get a separate space. Walls, combat encounters,
  route failures and crowd delays are absent. Different encounters can change
  later graph inputs and outcomes.

Use [load_unloaded](../src/village_run.rs) to bind a settlement and
`advance_to(absolute_time, on_social_pass)` to catch it up to a host deadline.
Time is in simulation seconds, with 720 per day for this scene. Pass `|_| {}`
to skip history collection. A host can keep multiple settlements and service
them at their individual `next_wake()` deadlines. Short calls and a single
long call deliver the same ordered events.

For a handoff, `LoadedVillage::unload` captures the clock, outstanding plans,
active conversations, stock, personal memories, beliefs, bonds and random
state. Resolve resident combat first. `LoadedVillage::resume` rebuilds a fresh
physical scene, checks resident bindings and searches for safe footing near
each estimated position. Switch ownership only after success and drop the
previous representation. The host restores settlement state in memory.
Player state, unrelated objects, combat, disk saves and automatic region
streaming remain outside this demo.

The comparison times each simulation loop separately from setup and includes
the same daily journal recording in both modes. Whole-process wall, CPU and
peak resident memory are measured on macOS or Linux with separate child
processes, excluding Cargo. Peak memory includes scene loading. It cannot
be multiplied by a village count to estimate steady-state memory. A paired
run measures one deterministic seed and scene.

## Who heard what

In **How word travels**, select an observation to see its original audience,
what people actually said later and who learned about it at each hop. The
viewer counts each person once per fact. Home blocks use the first listed
hangout, so a group spanning two blocks does not imply anyone teleported.
The daily breakdown reconstructs residents' memory use in delivery order.
Earlier reports without observations still open in the faith viewer.

The traversal game plugin composes two optional Rust plugins through
[Village Life](../crates/io-playground/src/life/stories.rs). Both use
[`io-nodes` for graph evaluation and `io-decision` for arbitration](decisions.md). No graph nodes are
created per fact or per exchange.

- [io-memory](../plugins/io-memory/src/lib.rs) stores a shared event with a
  host-defined key, actor, tag and payload. Each observer owns a reference,
  a time learned, a chain from the original witness and a list of people
  they told. The recall graph has five nodes. It ranks eligible facts by
  contextual relevance, age, hops and repetition.
- [io-conversation](../plugins/io-conversation/src/lib.rs) binds allowed
  predecessor moves and utility nodes once. The village uses 22 nodes for
  eleven moves. The host evaluates the opener and the reply on separate
  turns. It can abandon an exchange when combat or distance interrupts it.
  The plugin has no knowledge of religious beliefs, coordinates or scripts.

The village remembers hearing half a service and speaking or hearing tagged
faith lines. Attendance observers need line of sight within 5 m. Bystanders
can hear a line within 3.5 m with line of sight. The speaker and their
already checked partner hear it too. A topic describes the utterance, so
a character claiming something happened is evidence of the claim alone.

Direct faith discussions retain their existing priority and persuasion
rules. In other social slots, a memory can beat small talk. A witness may
ask the original speaker about their words or tell another person. The
listener can recognize a familiar account, sympathize, question hearsay,
approve or reflect. The audience learns the original fact when the opener
speaks. Retelling is limited to two partners per holder and three hops.
Relays do not apply devotion a second time or renew the original timestamp.

### Lifetime and scope

Each resident keeps up to 48 observations in order of acquisition. The
oldest leaves when full. Morning removes facts older than the current and
three preceding village days. Forgetting a conversation leaves its effects
on devotion and friendship intact. Today's inspection journal clears at
the next morning. Only the offline runner archives the full run.

The scene uses resident indices and a village-local sequence. The generic
plugins also accept compound IDs such as (origin, sequence). Each demo run covers one settlement. Inter-town visits still need stable
world-wide person and fact IDs and explicit routing between settlements.

## Devotion and dialogue

Each lay resident starts with independent scores in the range 0–100 for
Ember and Tide. A lead of at least 5 and a high score of at least 35 count
as a preference. Otherwise the resident is undecided. This label summarizes
the scores for the viewer. Both faiths remain eligible for attendance.
Clergy keep their assigned belief.

Each completed social conversation can build trust. An opener brings up
faith with a percentage chance of `25 + floor(strongest / 3) + 4 × min(bond, 4)`.
The bond counts previous social replies. Trades and directions never change
devotion. An interrupted opener can be remembered even when no scores change.

| Opener's state | Possible topic | Who makes the case |
| --- | --- | --- |
| Both scores below 35 | Doubt | Respondent |
| No clear lead, high score at least 35 | Divided loyalty | Respondent |
| Clear preference at 35–49 | Curiosity | Respondent |
| Clear preference at 50–74 | Invitation | Opener |
| Clear preference at 75–100 | Testimony | Opener |

A speaker needs a clear preference and at least 45 devotion to persuade.
Speakers gain influence as conviction and familiarity grow. A listener with
a strong competing faith resists. Scores use these formulas, rounding each
integer division down except for the explicit round and ceiling operations.

- Influence = devotion / 2 + lead / 4 + sociability / 5 + 4 × min(bond, 5).
- Resistance = 15 + max(0, listener's other score − listener's score for this faith) / 2.
- Conversation gain = round(max(0, influence − resistance) × (100 − listener's score for this faith) / 800).
- Sermon gain = ceil((100 − devotion) / 8) after hearing half of one service, at most once per day.

The other score drops by half the gain, rounded down. Both scores clamp to
0–100. There is no automatic loss for absence. These are tuning choices,
so a week can reveal feedback loops such as repeated attendance reinforcing
a small initial lead.

The catalogue has ten faith dialogue pools of eight lines each in
`tools/village_dialogue.json`, plus 32 paired exchanges for mornings,
familiar neighbors and evenings in `tools/village_small_talk.json`.
Lines are authored templates. The dialogue category, speaker, response and
persuasion result depend on the live participants. Text itself is not parsed.
The caption limit is 47 ASCII characters after substitution.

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

## How residents decide whether to attend

Seren and Mira speak at their own temples. The other 48 use the same
decision graph. Each compares reachable services, using that faith's
current devotion, affinity, speaker, friends and distance. Ties between
services go to the first in scene order. The best offer competes against
other activities. The clock opens attendance at 17:00 and closes it at 20:00.

### Attendance score

Add these terms. Each division rounds down before the terms are added.

| Input | Effect on attending |
| --- | --- |
| Devotion | Add the full `devotion` value, 0–100. |
| Prior relationship | Add `priestess_affinity` (0–100) divided by 5. |
| Personal history | Add 2 per social conversation with this priestess that reached a reply, up to 10 points. |
| Friends going | Add 8 each for the first three friends already going to or present at this temple. A friend has exchanged at least two social replies with this resident across separate conversations. |
| Time | Add 12 during gathering, 17:00–19:00. Add 0 during the sermon, 19:00–20:00. |
| Distance | Subtract 1 per complete 4 m of straight-line 3D distance to this resident's reserved place. |
| Work backlog | Subtract 8 per missing stock unit, with a full stock of 3. |
| Unfinished errand | Subtract 12 if the resident has a vendor lead and has yet to make a purchase today. |
| Perceived danger | Subtract 40 once if at least one other village resident is in combat within 12 m and visible to this resident. The default scene is peaceful. |

Each profile supplies initial devotion and priestess affinity for each temple.
The decision graph reads the current devotion score. Social replies accumulate across days in the current
session. Shopping and requests for directions do not increase these bonds.
Friends' plans are sampled before this tick's choices, so roster order cannot
create a chain reaction in one update.

### Competing choices

| Alternative | Points |
| --- | --- |
| Work | `diligence + 14 × (3 − stock)` |
| Rest | `30 + floor(routine / 4)` |
| Visit a social spot | `floor(sociability / 2) + floor(company / 4)`. Vendors do not take social trips. |

`routine` measures restlessness from work (0–100). `company` measures desire
for company (0–90). It grows with time and sociability, and resets after
conversation. An available partner must also agree before a chat begins.

The highest score wins. Ties favor the current activity, then rest, work,
a social trip and attendance in that order. Travel is eligible only when
the distance in meters is less than the seconds left before 20:00, assuming
1 m/s. This is a quick estimate. Actual travel uses navigation and collisions.

Residents reconsider roughly every five simulation seconds, allowing ongoing
conversations and breaks at meeting spots to finish. Once they accept, they
stay committed through the sermon unless combat intervenes. Combat takes
priority and allows a fresh decision afterward. The headless day report records who chose to attend and who heard each sermon.

## Walking through town

The shared surface motor checks whether a walker can continue directly to
the next route point before slowing down for an intermediate one. It checks
ground support and body clearance on the connecting segment. Sharp turns,
stance changes and the final destination still use precise arrival steering.

If another body blocks the path for 0.6–1.08 seconds, routine walkers try
a short sidestep, preferring their own right. They keep their destination
and request a route refresh after the detour. If the destination itself
is occupied, they wait nearby for it to open. Combat maneuvers and urgent
braking take priority over passing.

## Editing the scene

Edit `tools/build_village_life.py` and run `python3 tools/build_village_life.py`.
This reads the original Hillside Village scene for the characters, grass,
world boundaries and common settings. It leaves that demo unchanged.
Site coordinates in the generator are relative to the central block.
`tools/village_map.py` generates the rolling height field, lanes, building
placements and collision shapes. `tools/village_buildings.py` creates the
reusable furnishings, fires and roofs.

`schedule.seated_clips` selects the seated loops. Omit it to keep attendees
standing.

- The four durations, temples, dialogue and named groups of indices into `commons`
  live in `traversal.village_life.schedule`.
- Each resident's `hangouts` lists the areas they use. Sharing an area enables
  social conversations without prescribing a partner or a route.
- The navigation goal is the work site. A vendor's `counter` must have room
  for a customer. Each lay resident needs a `faiths` entry for
  each temple with devotion, priestess affinity and a separate service spot.
  Each priestess uses her work site as the pulpit. Regenerate older single-temple
  scenes before loading them with this version.
- The clock runs on simulation time. The optional `schedule.overnight` block
  specifies supper and night durations and the sleeping clip. Without it the
  schedule returns to morning immediately after the sermon.

The shared rig already includes all five clips. After rebuilding the base X Bot
export and manifests, append them in order with

```sh
blender -b --python tools/import_village_walk.py -- /path/to/Walking.fbx walk
blender -b --python tools/import_village_walk.py -- /path/to/Talking.fbx talk

```

The importer checks the bind pose, removes linear travel and preserves the
original hip sway. Upright walking is scaled to 2 m/s for the player and
1.6 m/s for residents. Other scenes retain their own animation bindings.
