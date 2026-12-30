use io_memory::{Costs, Fact, Memory, Recall};
use std::{sync::Arc, time::Duration};

fn fact(id: u64) -> Arc<Fact<u8, &'static str, [i32; 2]>> {
    Arc::new(Fact {
        id,
        actor: 7,
        tag: "moved",
        when: Duration::from_secs(id),
        payload: [5, 6],
    })
}

#[test]
fn hearsay_has_a_source_and_cannot_be_laundered() {
    let mut a = Memory::new(1, 2);
    let mut b = Memory::new(2, 2);
    let mut c = Memory::new(3, 2);
    let now = Duration::from_secs(4);
    let event = fact(1);
    assert!(a.witness(event.clone()));
    let original = a.get(1).unwrap();
    assert!(b.get(1).is_none());
    assert!(!b.hear(original, Duration::ZERO, 2));
    assert!(b.hear(original, now, 2));
    assert!(!b.hear(original, now, 2));
    assert!(!c.hear(b.get(1).unwrap(), now, 1));
    assert!(c.hear(b.get(1).unwrap(), now, 2));
    let indirect = c.get(1).unwrap();
    assert_eq!(indirect.path(), [1, 2, 3]);
    assert!(Arc::ptr_eq(&event, &indirect.fact));
    a.forget_before(now);
    assert!(!a.hear(indirect, now, 3));
    c.forget_before(now);
    assert!(c.entries().is_empty());
}

#[test]
fn bounded_recall_reacts_to_context_and_preserves_other_snapshots() {
    let mut m = Memory::new(1, 2);
    for i in 1..=3 {
        m.witness(fact(i));
    }
    assert!(m.get(1).is_none());
    let snapshot = m.clone();
    let mut recall = Recall::new().unwrap();
    let costs = Costs {
        unit: Duration::from_secs(1),
        age: 2,
        hop: 3,
        repeat: 5,
    };
    let now = Duration::from_secs(4);
    assert_eq!(
        recall
            .best(now, m.entries(), costs, |_| Some(8))
            .unwrap()
            .source,
        3
    );
    m.shared(3, 2);
    assert!(snapshot.get(3).unwrap().told().is_empty());
    assert_eq!(
        recall
            .best(now, m.entries(), costs, |_| Some(8))
            .unwrap()
            .source,
        2
    );
    assert_eq!(
        recall
            .best(now, m.entries(), costs, |e| (e.fact.id == 3).then_some(8))
            .unwrap()
            .utility,
        1
    );
    assert!(recall.best(now, m.entries(), costs, |_| None).is_none());
}

#[test]
fn independent_origins_can_reuse_sequence_numbers() {
    let mut visitor = Memory::new((1, 7), 4);
    for origin in [1, 2] {
        let mut witness = Memory::new((origin, 1), 4);
        let id = (origin, 42);
        witness.witness(Arc::new(Fact {
            id,
            actor: (origin, 2),
            when: Duration::ZERO,
            tag: 0,
            payload: (),
        }));
        assert!(visitor.hear(witness.get(id).unwrap(), Duration::ZERO, 2));
    }
    assert_eq!(visitor.entries().len(), 2);
    assert_eq!(visitor.get((2, 42)).unwrap().path(), [(2, 1), (1, 7)]);
}

#[test]
fn shared_history_releases_old_facts_even_after_many_turns() {
    let mut owners: Vec<_> = (0..50).map(|i| Memory::new(i, 48)).collect();
    let first = fact(1);
    let weak = Arc::downgrade(&first);
    for m in &mut owners {
        m.witness(first.clone());
    }
    drop(first);
    for id in 2..=10_000 {
        let event = fact(id);
        for m in &mut owners {
            m.witness(event.clone());
        }
        assert_eq!(Arc::strong_count(&event), 51);
    }
    assert!(weak.upgrade().is_none());
    for m in owners {
        assert_eq!(m.entries().len(), 48);
        assert_eq!(m.entries()[0].fact.id, 9953);
    }
}
