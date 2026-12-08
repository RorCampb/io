//! One consumer of the public contract. All game rules live in this test.
use io_planning::{Domain, Progress, Search, State, Transition};
use std::convert::Infallible;

#[derive(Clone, Debug)]
struct Coalition {
    allies: Vec<&'static str>,
    funds: u8,
    controls_temple: bool,
}

type Key = (Vec<&'static str>, u8, bool);
impl Coalition {
    fn state(mut self) -> State<Key, Self> {
        // Asking in different orders produces the same set of commitments.
        self.allies.sort_unstable();
        let key = (self.allies.clone(), self.funds, self.controls_temple);
        State { key, payload: self }
    }
}

struct Campaign {
    willing: &'static [&'static str],
}

impl Domain<Key, Coalition, String> for Campaign {
    type Error = Infallible;

    fn is_goal(&self, state: &State<Key, Coalition>) -> bool {
        state.payload.controls_temple
    }

    fn expand(
        &mut self,
        state: &State<Key, Coalition>,
        out: &mut Vec<Transition<Key, Coalition, String>>,
    ) -> Result<(), Self::Error> {
        let current = &state.payload;
        let mut offer = |next: Coalition, action, cost| {
            out.push(Transition {
                destination: next.state(),
                action,
                cost,
            });
        };
        for &name in self.willing {
            if !current.allies.contains(&name) {
                let mut next = current.clone();
                next.allies.push(name);
                offer(next, format!("ask {name}"), 1);
            }
        }
        if current.funds >= 5 {
            let mut next = current.clone();
            next.funds -= 5;
            next.allies.extend(["guard", "scout"]);
            offer(next, "hire".into(), 4);
        }
        if current.allies.len() >= 2 {
            offer(
                Coalition {
                    controls_temple: true,
                    ..current.clone()
                },
                "reclaim".into(),
                1,
            );
        }
        Ok(())
    }
}

#[test]
fn same_objective_different_resources_and_commitments() {
    for (willing, funds, expected) in [
        (
            &["Ada", "Ben"][..],
            5,
            Some((3, vec!["ask Ada", "ask Ben", "reclaim"])),
        ),
        (&["Ada"][..], 5, Some((5, vec!["hire", "reclaim"]))),
        (&["Ada"][..], 0, None),
    ] {
        let mut domain = Campaign { willing };
        let mut search = Search::new(
            Coalition {
                allies: vec![],
                funds,
                controls_temple: false,
            }
            .state(),
        );
        let progress = search.advance(&mut domain, 64).unwrap();
        if let Some((cost, actions)) = expected {
            assert_eq!(progress, Progress::Found);
            let plan = search.plan().unwrap();
            assert_eq!(plan.cost, cost);
            assert_eq!(
                plan.steps
                    .iter()
                    .map(|s| s.action.as_str())
                    .collect::<Vec<_>>(),
                actions
            );
            assert!(
                plan.steps
                    .last()
                    .unwrap()
                    .destination
                    .payload
                    .controls_temple
            );
        } else {
            assert_eq!(progress, Progress::Exhausted);
            assert!(search.plan().is_none());
        }
    }
}
