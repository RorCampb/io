use io_nodes::{Builder, Cadence::*};
use std::time::Duration;

#[test]
fn independent_bindings_propagate_changes_and_keep_slow_samples() {
    enum Op {
        Fast,
        Slow,
        Min,
        Double,
    }
    use Op::*;
    let mut b = Builder::new();
    let fast = b.add(Fast, EveryTick, []);
    let slow = b.add(Slow, Interval(Duration::from_secs(1)), []);
    let min = b.add(Min, OnChange, [fast, slow]);
    let result = b.add(Double, OnChange, [min]);
    let graph = b.finish(4).unwrap();
    let mut a = graph.bind::<i32>();
    let mut b = graph.bind::<i32>();
    let run = |s: &mut io_nodes::Instance<Op, i32>, ms, x, y| {
        s.evaluate(Duration::from_millis(ms), |op, inputs| match op {
            Fast => x,
            Slow => y,
            Min => *inputs.iter().min().unwrap(),
            Double => 2 * inputs.iter().next().unwrap(),
        });
    };
    run(&mut a, 0, 3, 7);
    assert_eq!(a.value(result), Some(&6));
    assert_eq!(b.value(result), None);
    run(&mut b, 200, 20, 10);
    run(&mut a, 500, 3, 1);
    assert!(a.ran(fast));
    assert!(!a.ran(slow) && !a.ran(min) && !a.ran(result));
    run(&mut a, 600, 8, 1);
    assert_eq!(a.value(result), Some(&14));
    run(&mut a, 700, 9, 1);
    assert!(a.ran(min) && !a.ran(result));
    run(&mut a, 1000, 9, 1);
    assert_eq!(a.value(result), Some(&2));
    assert_eq!(b.value(result), Some(&20));
    a.reset();
    assert_eq!(a.value(slow), None);
    run(&mut a, 1001, 9, 8);
    assert_eq!(a.value(result), Some(&16));
}

#[test]
fn invalid_graphs_fail_before_binding() {
    let mut b = Builder::new();
    let first = b.add((), EveryTick, []);
    b.add((), OnChange, [first]);
    assert!(b.finish(1).is_err());
    let mut b = Builder::new();
    b.add((), Interval(Duration::ZERO), []);
    assert!(b.finish(1).is_err());
    let mut b = Builder::new();
    b.add((), EveryTick, [first]);
    assert!(b.finish(1).is_err());
}
