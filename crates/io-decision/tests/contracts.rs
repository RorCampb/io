use io_decision::{arbitrate, Control, Proposal};
use io_nodes::{Builder, Cadence::*};
use std::time::Duration;

#[test]
fn arbitration_honors_priority_utility_ties_and_release() {
    let offer = |source, priority, utility| Proposal {
        source,
        priority,
        utility,
        action: source,
    };
    let a = offer('a', 1, 7);
    let b = offer('b', 1, 7);
    let c = offer('c', 1, 8);
    let d = offer('d', 2, -50);
    assert_eq!(arbitrate(Control::Open, [b, a]), Some(a));
    assert_eq!(arbitrate(Control::Open, [a, b]), Some(a));
    assert_eq!(arbitrate(Control::Current('b'), [a, b]), Some(b));
    assert_eq!(arbitrate(Control::Current('b'), [a, b, c]), Some(c));
    assert_eq!(arbitrate(Control::Current('c'), [a, c, d]), Some(d));
    assert_eq!(arbitrate(Control::Committed('b'), [d, b, c]), Some(b));
    assert_eq!(arbitrate(Control::Committed('b'), [d, c]), Some(d));
    assert_eq!(
        arbitrate(Control::Current('a'), []),
        None::<Proposal<char, char>>
    );
}

#[test]
fn event_driven_root_and_fast_graph_compete_without_losing_slow_state() {
    let mut b = Builder::new();
    let root = b.add("request", OnChange, []);
    let enabled = b.add("enabled", OnChange, [root]);
    let mut slow = b.finish(2).unwrap().bind::<bool>();
    let mut b = Builder::new();
    let fast_root = b.add("urgent", EveryTick, []);
    let mut fast = b.finish(1).unwrap().bind::<bool>();

    for (tick, expected) in [Some("slow"), Some("fast"), Some("slow"), None]
        .into_iter()
        .enumerate()
    {
        let now = Duration::from_secs(tick as u64);
        if tick == 1 || tick == 3 {
            assert!(slow.invalidate(root));
        }
        slow.evaluate(now, |op, inputs| match *op {
            "request" => tick != 3,
            _ => inputs.iter().all(|x| *x),
        });
        fast.evaluate(now, |_, _| tick == 1);
        assert_eq!(slow.ran(enabled), tick == 0 || tick == 3);
        let winner = arbitrate(
            Control::Open,
            [
                slow.value(enabled).copied().unwrap().then_some(Proposal {
                    source: 1,
                    priority: 1,
                    utility: 1,
                    action: "slow",
                }),
                fast.value(fast_root).copied().unwrap().then_some(Proposal {
                    source: 2,
                    priority: 2,
                    utility: 1,
                    action: "fast",
                }),
            ]
            .into_iter()
            .flatten(),
        );
        assert_eq!(winner.map(|p| p.action), expected);
    }
}
