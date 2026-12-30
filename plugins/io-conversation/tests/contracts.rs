use io_conversation::{Move, Turns};
use std::time::Duration;
#[test]
fn transitions_gate_scoring_and_each_participant_can_withdraw() {
    let mut t = Turns::new(
        vec![
            Move {
                key: "ask",
                after: vec![],
            },
            Move {
                key: "decline",
                after: vec!["ask"],
            },
            Move {
                key: "answer",
                after: vec!["ask"],
            },
            Move {
                key: "thanks",
                after: vec!["answer"],
            },
        ],
        8,
    )
    .unwrap();
    let now = Duration::ZERO;
    let start = t.choose(now, None, |key| {
        assert_eq!(key, "ask");
        Some(1)
    });
    assert_eq!(start, Some("ask"));
    let positive = t.choose(now, start, |_| Some(5));
    assert_eq!(positive, Some("answer"));
    assert_eq!(
        t.choose(now, start, |key| (key == "decline").then_some(1)),
        Some("decline")
    );
    assert_eq!(t.choose(now, positive, |_| Some(0)), Some("thanks"));
    assert_eq!(t.choose(now, Some("decline"), |_| panic!()), None);
    assert_eq!(t.choose(now, start, |_| None), None);
}
#[test]
fn invalid_rules_and_excess_budget_are_rejected() {
    let start = Move {
        key: 1,
        after: vec![],
    };
    assert!(Turns::new(vec![start.clone()], 1).is_err());
    assert!(Turns::new(vec![start.clone(), start.clone()], 4).is_err());
    assert!(Turns::new(
        vec![
            start,
            Move {
                key: 2,
                after: vec![3]
            }
        ],
        4
    )
    .is_err());
}
