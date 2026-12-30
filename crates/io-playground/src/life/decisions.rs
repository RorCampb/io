//! Every resident shares the graph. Needs and eligible actions are local.
use io_decision::{arbitrate, Control, Proposal};
use io_nodes::{operations::weighted_sum, Builder, Cadence::*, Instance, NodeId};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Choice {
    Idle,
    Work,
    Walk,
    Visit,
    Talk,
    Attend,
}

#[derive(Clone, Copy, Debug)]
enum Check {
    Evening,
    Motivation,
    Relationships,
    Costs,
    Workload,
    Restlessness,
    Company,
    Lead,
    Idle,
    Work,
    Walk,
    Visit,
    Talk,
    Attend,
}

#[derive(Clone, Debug)]
pub(super) struct Mind {
    graph: Instance<Check, i32>,
    outputs: [(Choice, NodeId); 6],
    evening: Option<EveningFacts>,
}
/// Inputs captured before any actor changes plans on this tick.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EveningFacts {
    pub temple: usize,
    pub gathering: bool,
    pub devotion: u8,
    pub affinity: u8,
    pub priestess_bond: u8,
    pub friends: u8,
    pub meters: f32,
    pub pending_errand: bool,
    pub danger: bool,
    pub sociability: u8,
    pub vendor: bool,
    pub seconds_left: f32,
}

impl EveningFacts {
    fn relationships(self) -> i32 {
        i32::from(self.affinity) / 5
            + 2 * i32::from(self.priestess_bond.min(5))
            + 8 * i32::from(self.friends.min(3))
    }
    fn travel_cost(self) -> i32 {
        (self.meters / 4.) as i32
    }
    // Only these terms differ between concurrent services. Keep an evening
    // context even if none can be reached, so the other choices still score.
    pub fn rank(self) -> (bool, i32, std::cmp::Reverse<usize>) {
        (
            self.meters < self.seconds_left,
            i32::from(self.devotion) + self.relationships() - self.travel_cost(),
            std::cmp::Reverse(self.temple),
        )
    }
}

pub(super) struct Facts {
    pub evening: Option<EveningFacts>,
    pub stock: u8,
    pub diligence: u8,
    pub routine: f32,
    pub company: f32,
    pub lead: bool,
}
impl Mind {
    pub fn new() -> Result<Self, &'static str> {
        use Check::*;
        let mut g = Builder::new();
        let evening = g.add(Evening, EveryTick, []);
        let motive = g.add(Motivation, EveryTick, []);
        let ties = g.add(Relationships, EveryTick, []);
        let costs = g.add(Costs, EveryTick, []);
        let stock = g.add(Workload, EveryTick, []);
        let restless = g.add(Restlessness, EveryTick, []);
        let social = g.add(Company, EveryTick, []);
        let news = g.add(Lead, EveryTick, []);
        let outputs = [
            (
                Choice::Idle,
                g.add(Idle, OnChange, [evening, restless, social]),
            ),
            (
                Choice::Work,
                g.add(Work, OnChange, [evening, stock, restless]),
            ),
            (Choice::Walk, g.add(Walk, EveryTick, [restless, social])),
            (Choice::Visit, g.add(Visit, OnChange, [news, social])),
            (Choice::Talk, g.add(Talk, OnChange, [social])),
            (
                Choice::Attend,
                g.add(Attend, OnChange, [motive, ties, costs]),
            ),
        ];
        Ok(Self {
            graph: g.finish(14)?.bind(),
            evening: None,
            outputs,
        })
    }

    pub fn evaluate(&mut self, now: Duration, facts: Facts) {
        use Check::*;
        self.evening = facts.evening;
        let e = facts.evening.unwrap_or_default();
        let missing = 3 - i32::from(facts.stock);
        self.graph.evaluate(now, |op, inputs| {
            let mut args = inputs.iter().copied();
            let mut arg = || args.next().expect("declared decision input");
            match op {
                Evening => i32::from(facts.evening.is_some()),
                Motivation => i32::from(e.devotion) + 12 * i32::from(e.gathering),
                Relationships => e.relationships(),
                Costs => {
                    e.travel_cost()
                        + 8 * missing
                        + 12 * i32::from(e.pending_errand)
                        + 40 * i32::from(e.danger)
                }
                Attend => weighted_sum(&inputs, [1, 1, -1]).expect("motive, ties and costs"),
                Workload => {
                    let drive = i32::from(facts.diligence);
                    let workload = missing * 14 + drive;
                    if facts.evening.is_some() {
                        workload
                    } else {
                        workload + (drive - 60).max(0)
                    }
                }
                Restlessness => facts.routine as i32,
                Company => facts.company as i32,
                Lead => i32::from(facts.lead),
                Idle => {
                    if arg() == 1 {
                        30 + arg() / 4
                    } else {
                        50 - arg() / 2 - arg() / 2
                    }
                }
                Work => {
                    if arg() == 1 {
                        arg()
                    } else {
                        12 + arg() - arg() / 4
                    }
                }
                Walk => {
                    let (routine, company) = (arg(), arg());
                    if facts.evening.is_some() {
                        i32::from(e.sociability) / 2 + company / 4
                    } else {
                        routine + company / 3
                    }
                }
                Visit => 78 * arg() + arg() / 4,
                Talk => 2 * arg(),
            }
        });
    }
    pub fn selected_temple(&self) -> usize {
        self.evening
            .expect("attendance requires an evening offer")
            .temple
    }
    pub fn choose(
        &self,
        current: Choice,
        can_change: bool,
        can_visit: bool,
        partner_bonus: Option<i32>,
    ) -> Choice {
        use Choice::*;
        let offers = self.outputs.iter().filter_map(|&(action, node)| {
            if action == Attend && !self.evening.is_some_and(|e| e.meters < e.seconds_left) {
                return None;
            }
            if action == Walk && self.evening.is_some_and(|e| e.vendor) {
                return None;
            }
            if (action != current && !can_change && action != Talk)
                || (action == Visit && !can_visit && action != current)
            {
                return None;
            }
            let bonus = if action == Talk { partner_bonus? } else { 0 };
            Some(Proposal {
                source: action,
                priority: 1,
                utility: *self.graph.value(node)? + bonus,
                action,
            })
        });
        arbitrate(Control::Current(current), offers)
            .expect("current activity is eligible")
            .action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Choice::*;

    #[test]
    fn referral_changes_an_eligible_plan_and_does_not_assign_a_route() {
        let mut mind = Mind::new().unwrap();
        for lead in [false, true] {
            mind.evaluate(
                Duration::from_secs(u64::from(lead)),
                Facts {
                    evening: None,
                    stock: 1,
                    diligence: 26,
                    routine: 10.,
                    company: 16.,
                    lead,
                },
            );
            assert_eq!(
                mind.choose(Work, true, lead, None),
                if lead { Visit } else { Work }
            );
            assert_eq!(mind.choose(Work, true, false, None), Work);
            assert_eq!(mind.choose(Work, false, lead, None), Work);
        }
    }

    #[test]
    fn a_quiet_resident_with_full_stock_can_have_no_destination() {
        let mut mind = Mind::new().unwrap();
        mind.evaluate(
            Duration::ZERO,
            Facts {
                evening: None,
                stock: 3,
                diligence: 24,
                routine: 0.,
                company: 0.,
                lead: false,
            },
        );
        assert_eq!(mind.choose(Work, true, false, None), Idle);
    }

    #[test]
    fn residents_can_decline_company_and_prefer_different_activities() {
        let mut worker = Mind::new().unwrap();
        let mut neighbor = worker.clone();
        worker.evaluate(
            Duration::ZERO,
            Facts {
                evening: None,
                stock: 0,
                diligence: 80,
                routine: 0.,
                company: 20.,
                lead: false,
            },
        );
        neighbor.evaluate(
            Duration::ZERO,
            Facts {
                evening: None,
                stock: 3,
                diligence: 40,
                routine: 60.,
                company: 80.,
                lead: false,
            },
        );
        assert_eq!(worker.choose(Work, true, false, Some(0)), Work);
        assert_eq!(neighbor.choose(Work, true, false, None), Walk);
        assert_eq!(neighbor.choose(Work, true, false, Some(0)), Talk);
    }

    fn choose_at_service(e: EveningFacts, stock: u8, diligence: u8) -> Choice {
        let mut mind = Mind::new().unwrap();
        mind.evaluate(
            Duration::ZERO,
            Facts {
                evening: Some(e),
                stock,
                diligence,
                routine: 0.,
                company: 0.,
                lead: false,
            },
        );
        mind.choose(Work, true, false, None)
    }

    #[test]
    fn evening_ties_keep_work_and_each_positive_input_can_break_one() {
        // Work = 50. Gathering bonus + devotion - distance = 50.
        let base = EveningFacts {
            gathering: true,
            devotion: 40,
            meters: 8.,
            seconds_left: 90.,
            ..Default::default()
        };
        assert_eq!(choose_at_service(base, 3, 50), Work);
        for e in [
            EveningFacts {
                devotion: 41,
                ..base
            },
            EveningFacts {
                affinity: 5,
                ..base
            },
            EveningFacts {
                priestess_bond: 1,
                ..base
            },
            EveningFacts { friends: 1, ..base },
            EveningFacts {
                meters: 7.9,
                ..base
            },
        ] {
            assert_eq!(choose_at_service(e, 3, 50), Attend);
        }
    }

    #[test]
    fn urgency_danger_and_travel_can_outweigh_devotion() {
        let base = EveningFacts {
            gathering: true,
            devotion: 40,
            seconds_left: 90.,
            ..Default::default()
        };
        assert_eq!(choose_at_service(base, 3, 50), Attend);
        assert_eq!(choose_at_service(base, 2, 50), Work);
        for e in [
            EveningFacts {
                gathering: false,
                ..base
            },
            EveningFacts {
                pending_errand: true,
                ..base
            },
            EveningFacts {
                danger: true,
                ..base
            },
            EveningFacts { meters: 8., ..base },
            EveningFacts {
                meters: 1.,
                seconds_left: 1.,
                ..base
            },
        ] {
            assert_eq!(choose_at_service(e, 3, 50), Work);
        }
    }

    #[test]
    fn evening_alternatives_and_relationship_caps() {
        let base = EveningFacts {
            seconds_left: 90.,
            ..Default::default()
        };
        assert_eq!(choose_at_service(base, 3, 10), Idle);
        assert_eq!(
            choose_at_service(
                EveningFacts {
                    sociability: 100,
                    ..base
                },
                3,
                10
            ),
            Walk
        );
        assert_eq!(
            choose_at_service(
                EveningFacts {
                    sociability: 100,
                    vendor: true,
                    ..base
                },
                3,
                10
            ),
            Idle
        );
        let ties = EveningFacts {
            friends: 10,
            priestess_bond: 10,
            affinity: 99,
            ..base
        };
        // 24 from friends, 10 from actual conversations, 19 from prior affinity.
        assert_eq!(choose_at_service(ties, 3, 53), Work);
        assert_eq!(choose_at_service(ties, 3, 52), Attend);
    }
}
