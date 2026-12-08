# Planning over typed states

[`io-planning`](../crates/io-planning/src/lib.rs) provides incremental A* using only the Rust standard library. Each caller supplies a domain and an initial state. The caller chooses the objective, schedules work and decides whether to execute the result.

## Defining a domain

- `State<K, P>` pairs an identity key with a payload. Keys support cloning, hashing and ordering. Payloads only need to support cloning. Prefer small payloads or shared immutable data for large branches.
- Equal keys let the search discard a more expensive arrival. Include everything that changes available actions, their costs or goal satisfaction in the key. For example, two groups of equal size may still have different capabilities. Sort unordered sets before using them as keys.
- `Domain::is_goal` evaluates a predicate on the state. Any number of states may satisfy it.
- `Domain::expand` appends legal transitions to an empty, reusable buffer. Each transition carries its destination, an action and a positive integer cost. An error rejects the whole expansion. Costs beyond `u64::MAX` are skipped.
- `Domain::heuristic` defaults to zero. An estimate must be a lower bound on the remaining cost. The search reopens a state if a cheaper path appears.

## Running a search

Create a `Search::new(start)` and call `advance(&mut domain, budget)` until it returns `Found` or `Exhausted`. Each slice processes up to `budget` queue entries, including stale ones. The domain controls work per expansion. A budget of zero leaves progress unchanged.

On success, `plan()` returns the total cost and ordered transitions, excluding the starting state. An already satisfied goal yields an empty plan costing zero. Tie breaking uses estimated total cost, accumulated cost, then key. Keep expansion order deterministic for equal-cost alternatives to the same key.

Use stable inputs for each search. If the objective or relevant facts change, discard the search and start again. Check assumptions before applying the proposed actions to live state.

## Examples

[Traversal](../crates/io-traversal/src/navigation/search.rs) uses the route provider's node as the key and a position as the payload. It owns collision checks, the second pass for temporary blockers and the entry and exit actions. Inline stepping and background workers call the same adapter.

[The social test](../crates/io-planning/tests/social.rs) uses commitments, funds and temple control. The same objective produces recruitment, hiring or no feasible plan depending on the starting conditions. This fixture assumes known responses and runs only in tests.

```sh
cargo test -p io-planning
```
