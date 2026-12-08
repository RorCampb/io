use io_planning::{Domain, Error, Progress, Search, State, Transition};

struct Graph {
    edges: &'static [(char, char, u64)],
    estimates: &'static [(char, u64)],
    fail: bool,
}

fn state(key: char) -> State<char, ()> {
    State { key, payload: () }
}

impl Domain<char, (), (char, char)> for Graph {
    type Error = &'static str;
    fn is_goal(&self, s: &State<char, ()>) -> bool {
        s.key == 'z'
    }
    fn heuristic(&self, s: &State<char, ()>) -> u64 {
        self.estimates
            .iter()
            .find(|p| p.0 == s.key)
            .map_or(0, |p| p.1)
    }
    fn expand(
        &mut self,
        s: &State<char, ()>,
        out: &mut Vec<Transition<char, (), (char, char)>>,
    ) -> Result<(), Self::Error> {
        assert!(out.is_empty());
        for &(from, to, cost) in self.edges {
            if from == s.key {
                out.push(Transition {
                    destination: state(to),
                    action: (from, to),
                    cost,
                });
            }
        }
        if self.fail {
            return Err("unavailable");
        }
        Ok(())
    }
}

#[test]
fn cheaper_duplicate_replaces_parent_and_stale_pop_spends_budget() {
    let mut graph = Graph {
        edges: &[
            ('a', 'b', 4),
            ('a', 'c', 1),
            ('c', 'b', 1),
            ('b', 'z', 5),
            ('b', 'a', 1),
        ],
        estimates: &[],
        fail: false,
    };
    let mut search = Search::new(state('a'));
    assert_eq!(search.advance(&mut graph, 0), Ok(Progress::Pending));
    assert_eq!(search.expanded(), 0);
    assert_eq!(search.advance(&mut graph, 3), Ok(Progress::Pending));
    let mut snapshot = search.clone();
    assert_eq!(search.advance(&mut graph, 1), Ok(Progress::Pending));
    assert_eq!(search.expanded(), 3);
    assert_eq!(search.advance(&mut graph, 1), Ok(Progress::Found));
    assert_eq!(search.advance(&mut graph, 10), Ok(Progress::Found));
    assert_eq!(search.expanded(), 4);
    assert!(snapshot.plan().is_none());
    assert_eq!(snapshot.advance(&mut graph, 2), Ok(Progress::Found));
    assert_eq!(snapshot.plan(), search.plan());
    let plan = search.plan().unwrap();
    assert_eq!(plan.cost, 7);
    assert_eq!(
        plan.steps
            .iter()
            .map(|s| (s.action, s.cost))
            .collect::<Vec<_>>(),
        [(('a', 'c'), 1), (('c', 'b'), 1), (('b', 'z'), 5)]
    );
}

#[test]
fn admissible_inconsistent_estimate_can_reopen_a_state() {
    let mut graph = Graph {
        edges: &[('a', 'b', 4), ('a', 'c', 1), ('c', 'b', 1), ('b', 'z', 5)],
        estimates: &[('c', 6)],
        fail: false,
    };
    let mut search = Search::new(state('a'));
    assert_eq!(search.advance(&mut graph, 5), Ok(Progress::Found));
    assert_eq!(search.expanded(), 5);
    assert_eq!(search.plan().unwrap().cost, 7);
}

#[test]
fn failed_expansions_do_not_publish_partial_transitions() {
    let mut graph = Graph {
        edges: &[('a', 'z', 1)],
        estimates: &[],
        fail: true,
    };
    let mut search = Search::new(state('a'));
    assert_eq!(
        search.advance(&mut graph, 2),
        Err(Error::Domain("unavailable"))
    );
    graph.fail = false;
    graph.edges = &[('a', 'z', 1), ('a', 'b', 0)];
    assert_eq!(search.advance(&mut graph, 2), Err(Error::ZeroCost));
    assert_eq!(search.expanded(), 0);
    graph.edges = &[('a', 'b', u64::MAX), ('b', 'z', 1)];
    assert_eq!(search.advance(&mut graph, 2), Ok(Progress::Exhausted));
    assert_eq!(search.advance(&mut graph, 2), Ok(Progress::Exhausted));
    assert!(search.plan().is_none());
}

#[test]
fn initial_goal_needs_no_actions_or_expansion_callback() {
    let mut graph = Graph {
        edges: &[],
        estimates: &[],
        fail: true,
    };
    let mut search = Search::new(state('z'));
    assert_eq!(search.advance(&mut graph, 1), Ok(Progress::Found));
    let plan = search.plan().unwrap();
    assert_eq!(plan.cost, 0);
    assert!(plan.steps.is_empty());
}
