//! Squad policies. A local action owns movement until its executor releases it.
//! Tactical positioning runs at a lower rate than perception and defence.
use super::BattlePhase;
use io_decision::{arbitrate, Control, Proposal};
use io_nodes::{operations::Logic, Builder, Cadence::*, Instance, NodeId};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Motion {
    Tactics,
    Evade,
    ContinueLocal,
}

pub(super) fn motion(local_active: bool, dodge_due: bool) -> Motion {
    use Motion::*;
    let control = if local_active {
        Control::Committed(ContinueLocal)
    } else {
        Control::Open
    };
    let offer = |action, priority| Proposal {
        source: action,
        priority,
        utility: 0,
        action,
    };
    arbitrate(
        control,
        [
            Some(offer(Tactics, 10)),
            dodge_due.then_some(offer(Evade, 100)),
            local_active.then_some(offer(ContinueLocal, 10)),
        ]
        .into_iter()
        .flatten(),
    )
    .expect("tactics always available")
    .action
}

#[derive(Clone, Copy, Debug)]
enum Check {
    Direct,
    Stale,
    AtStation,
    Gate(Logic),
}

#[derive(Clone, Debug)]
pub(super) struct Tactics {
    graph: Instance<Check, bool>,
    stale: NodeId,
    station: NodeId,
    engage: NodeId,
}

impl Tactics {
    pub fn new(period: f32) -> Result<Self, &'static str> {
        use Check::*;
        let mut g = Builder::new();
        let direct = g.add(Direct, EveryTick, []);
        let stale = g.add(Stale, EveryTick, []);
        let station = g.add(AtStation, Interval(Duration::from_secs_f32(period)), []);
        let engage = g.add(Gate(Logic::All), OnChange, [direct, station]);
        Ok(Self {
            graph: g.finish(4)?.bind(),
            stale,
            station,
            engage,
        })
    }

    pub fn reset(&mut self) {
        self.graph.reset();
    }

    /// A position sample may only establish a new engagement on its own tick.
    /// Losing direct sight drops engagement immediately between samples.
    pub fn decide(
        &mut self,
        now: f64,
        seen_at: f64,
        direct: bool,
        previous: BattlePhase,
        at_station: impl Fn() -> bool,
    ) -> (BattlePhase, bool) {
        use Check::*;
        self.graph
            .evaluate(Duration::from_secs_f64(now), |op, inputs| match op {
                Direct => direct,
                Stale => now - seen_at > 1.5,
                AtStation => at_station(),
                Gate(gate) => gate.evaluate(&inputs),
            });
        let refresh = self.graph.ran(self.station);
        let stale = self.graph.value(self.stale) == Some(&true);
        let engage = (previous == BattlePhase::Engaged && direct)
            || (refresh && self.graph.value(self.engage) == Some(&true));
        let choice = arbitrate(
            Control::Open,
            [
                Some(Proposal {
                    source: 0,
                    priority: 10,
                    utility: 0,
                    action: BattlePhase::Pursuing,
                }),
                engage.then_some(Proposal {
                    source: 1,
                    priority: 10,
                    utility: 1,
                    action: BattlePhase::Engaged,
                }),
                stale.then_some(Proposal {
                    source: 2,
                    priority: 20,
                    utility: 0,
                    action: BattlePhase::Searching,
                }),
            ]
            .into_iter()
            .flatten(),
        )
        .expect("a remembered target can be pursued");
        (choice.action, refresh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_motion_suppresses_overlaps_then_releases_control() {
        assert_eq!(motion(false, false), Motion::Tactics);
        assert_eq!(motion(false, true), Motion::Evade);
        assert_eq!(motion(true, true), Motion::ContinueLocal);
        assert_eq!(motion(true, false), Motion::ContinueLocal);
        assert_eq!(motion(false, false), Motion::Tactics);
    }

    #[test]
    fn reaction_and_loss_of_sight_do_not_wait_for_position_refresh() {
        use BattlePhase::*;
        let mut t = Tactics::new(0.75).unwrap();
        assert_eq!(t.decide(0., 0., true, Preparing, || true), (Engaged, true));
        assert_eq!(
            t.decide(0.1, 0., false, Engaged, || panic!()),
            (Pursuing, false)
        );
        assert_eq!(
            t.decide(0.2, 0.2, true, Pursuing, || panic!()),
            (Pursuing, false)
        );
        assert_eq!(
            t.decide(0.75, 0.75, true, Pursuing, || true),
            (Engaged, true)
        );
        assert_eq!(t.decide(2., 0., false, Engaged, || true), (Searching, true));
        t.reset();
        assert_eq!(
            t.decide(2.01, 2., true, Preparing, || false),
            (Pursuing, true)
        );
    }
}
