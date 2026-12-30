//! One independently bound melee graph per NPC. The graph proposes actions.
//! Only the combat executor may start an animation or open a strike window.
use io_decision::{arbitrate, Control, Proposal};
use io_nodes::{operations::Logic, Builder, Cadence::*, Instance, NodeId};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MeleeChoice {
    Punch,
    Watch,
    Block,
}

#[derive(Clone, Copy, Debug)]
enum Check {
    Incoming,
    ReactionDue,
    Direct,
    WillGuard,
    CanBlock,
    CanStrike,
    Gate(Logic),
}

#[derive(Clone, Debug)]
pub(super) struct Melee {
    graph: Instance<Check, bool>,
    incoming: NodeId,
    block: NodeId,
    punch: NodeId,
    pub last: Option<MeleeChoice>,
}

pub(super) struct Inputs {
    pub actor: u64,
    pub attack: Option<u64>,
    pub reaction_due: bool,
    pub fresh_direct: bool,
    pub guard_chance: f32,
    pub can_block: bool,
    pub can_strike: bool,
}

impl Melee {
    pub fn new() -> Result<Self, &'static str> {
        use Check::*;
        let mut g = Builder::new();
        let incoming = g.add(Incoming, EveryTick, []);
        let due = g.add(ReactionDue, EveryTick, []);
        let direct = g.add(Direct, EveryTick, []);
        let willing = g.add(WillGuard, EveryTick, []);
        let ready = g.add(CanBlock, EveryTick, []);
        let noticed = g.add(Gate(Logic::All), OnChange, [incoming, direct]);
        let block = g.add(Gate(Logic::All), OnChange, [noticed, due, willing, ready]);
        let punch = g.add(CanStrike, EveryTick, []);
        Ok(Self {
            graph: g.finish(8)?.bind(),
            incoming,
            block,
            punch,
            last: None,
        })
    }

    pub fn decide(&mut self, time: f64, facts: Inputs) -> Option<MeleeChoice> {
        use Check::*;
        use MeleeChoice::*;
        self.graph
            .evaluate(Duration::from_secs_f64(time), |op, inputs| match op {
                Incoming => facts.attack.is_some(),
                ReactionDue => facts.reaction_due,
                Direct => facts.fresh_direct,
                WillGuard => facts.attack.is_some_and(|sequence| {
                    // Same sample throughout the attack, independent of tick rate.
                    let roll = sequence
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(facts.actor.wrapping_mul(1442695040888963407));
                    (roll >> 32) as f64 / f64::from(u32::MAX) < f64::from(facts.guard_chance)
                }),
                CanBlock => facts.can_block,
                CanStrike => facts.can_strike,
                Gate(gate) => gate.evaluate(&inputs),
            });
        let offer = |node, priority, action| {
            (self.graph.value(node) == Some(&true)).then_some(Proposal {
                source: node,
                priority,
                utility: 0,
                action,
            })
        };
        // Even before a block is due, an incoming attack defers starting a punch.
        self.last = arbitrate(
            Control::Open,
            [
                offer(self.punch, 10, Punch),
                offer(self.incoming, 20, Watch),
                offer(self.block, 30, Block),
            ]
            .into_iter()
            .flatten(),
        )
        .map(|p| p.action);
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imminent_attack_defers_offense_and_requires_fresh_direct_sight_to_block() {
        use MeleeChoice::*;
        let mut actor = Melee::new().unwrap();
        let input = |attack, reaction_due, fresh_direct, can_block| Inputs {
            actor: 42,
            attack,
            reaction_due,
            fresh_direct,
            can_block,
            guard_chance: 1.,
            can_strike: true,
        };
        assert_eq!(
            actor.decide(0., input(None, false, true, true)),
            Some(Punch)
        );
        let other = actor.clone();
        assert_eq!(
            actor.decide(0.1, input(Some(1), false, true, true)),
            Some(Watch)
        );
        assert_eq!(
            actor.decide(0.2, input(Some(1), true, false, true)),
            Some(Watch)
        );
        assert_eq!(
            actor.decide(0.22, input(Some(1), true, true, false)),
            Some(Watch)
        );
        assert_eq!(
            actor.decide(0.23, input(Some(1), true, true, true)),
            Some(Block)
        );
        assert_eq!(other.last, Some(Punch));
        assert_eq!(
            actor.decide(0.3, input(None, false, true, true)),
            Some(Punch)
        );
    }
}
