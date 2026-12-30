use io_nodes::{
    operations::{compare, saturating_subtract, weighted_sum, Logic},
    Builder,
    Cadence::*,
};
use std::{cmp::Ordering, time::Duration};

#[test]
fn shared_gates_compose_with_custom_sources() {
    enum Op {
        Source(usize),
        Gate(Logic),
    }
    use Op::*;
    let mut b = Builder::new();
    let a = b.add(Source(0), EveryTick, []);
    let c = b.add(Source(1), EveryTick, []);
    let all = b.add(Gate(Logic::All), OnChange, [a, c]);
    let any = b.add(Gate(Logic::Any), OnChange, [a, c]);
    let empty_all = b.add(Gate(Logic::All), OnChange, []);
    let empty_any = b.add(Gate(Logic::Any), OnChange, []);
    let mut g = b.finish(6).unwrap().bind();
    for (tick, flags) in [[true, true], [true, false], [false, false]]
        .into_iter()
        .enumerate()
    {
        g.evaluate(Duration::from_secs(tick as u64), |op, inputs| match op {
            Source(i) => flags[*i],
            Gate(gate) => gate.evaluate(&inputs),
        });
        assert_eq!(g.value(all), Some(&(flags[0] && flags[1])));
        assert_eq!(g.value(any), Some(&(flags[0] || flags[1])));
        assert_eq!(g.value(empty_all), Some(&true));
        assert_eq!(g.value(empty_any), Some(&false));
    }
}

#[test]
fn input_order_arity_and_saturation_are_explicit() {
    enum Op {
        Value(i32),
        Score,
        Remainder,
        Check,
    }
    use Op::*;
    let mut b = Builder::new();
    let a = b.add(Value(7), EveryTick, []);
    let c = b.add(Value(3), EveryTick, []);
    let low = b.add(Value(i32::MIN), EveryTick, []);
    let score = b.add(Score, OnChange, [c, a]);
    let rest = b.add(Remainder, OnChange, [low, c]);
    b.add(Check, OnChange, [score]);
    let mut g = b.finish(6).unwrap().bind();
    g.evaluate(Duration::ZERO, |op, inputs| match op {
        Value(v) => {
            assert_eq!(saturating_subtract(&inputs), None);
            *v
        }
        Score => {
            assert_eq!(compare(&inputs), Some(Ordering::Less));
            weighted_sum(&inputs, [2, -1]).unwrap()
        }
        Remainder => saturating_subtract(&inputs).unwrap(),
        Check => {
            assert_eq!(compare(&inputs), None);
            assert_eq!(weighted_sum(&inputs, [1, 2]), None);
            assert_eq!(weighted_sum(&inputs, []), None);
            0
        }
    });
    assert_eq!(g.value(score), Some(&-1));
    assert_eq!(g.value(rest), Some(&i32::MIN));
}
