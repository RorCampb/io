//! Every resident shares the graph. Needs and eligible actions are local.
use io_decision::{arbitrate, Builder, Cadence::*, Control, Instance, NodeId, Proposal};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Choice {
    Idle,
    Work,
    Walk,
    Visit,
    Talk,
}

#[derive(Clone, Copy, Debug)]
enum Check {
    Workload,
    Restlessness,
    Company,
    Lead,
    Idle,
    Work,
    Walk,
    Visit,
    Talk,
}

#[derive(Clone, Debug)]
pub(super) struct Mind {
    graph: Instance<Check, i32>,
    outputs: [(Choice, NodeId); 5],
}
pub(super) struct Facts {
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
        let stock = g.add(Workload, EveryTick, []);
        let restless = g.add(Restlessness, EveryTick, []);
        let social = g.add(Company, EveryTick, []);
        let news = g.add(Lead, EveryTick, []);
        let outputs = [
            (Choice::Idle, g.add(Idle, OnChange, [restless, social])),
            (Choice::Work, g.add(Work, OnChange, [stock, restless])),
            (Choice::Walk, g.add(Walk, OnChange, [restless, social])),
            (Choice::Visit, g.add(Visit, OnChange, [news, social])),
            (Choice::Talk, g.add(Talk, OnChange, [social])),
        ];
        Ok(Self {
            graph: g.finish(9)?.bind(),
            outputs,
        })
    }

    pub fn evaluate(&mut self, now: Duration, facts: Facts) {
        use Check::*;
        self.graph.evaluate(now, |op, inputs| {
            let mut args = inputs.iter().copied();
            let mut arg = || args.next().expect("declared decision input");
            match op {
                Workload => {
                    let drive = i32::from(facts.diligence);
                    (3 - i32::from(facts.stock)) * 14 + drive + (drive - 60).max(0)
                }
                Restlessness => facts.routine as i32,
                Company => facts.company as i32,
                Lead => i32::from(facts.lead),
                Idle => 50 - arg() / 2 - arg() / 2,
                Work => 12 + arg() - arg() / 4,
                Walk => arg() + arg() / 3,
                Visit => 78 * arg() + arg() / 4,
                Talk => 2 * arg(),
            }
        });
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
}
