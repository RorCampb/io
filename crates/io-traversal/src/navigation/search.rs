//! Adapt movement rules to the shared search. Only traversal understands
//! endpoint connectors, physical clearance and temporary occupancy.
use super::{
    distance, Agent, Endpoints, Knowledge, Location, Navigation, RouteProvider, State, Waypoint,
};
use io_planning::{Domain, Progress, Search, State as Node, Transition};
use io_types::Vec3;
use io_world::WorldView;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    AvoidActors,
    ConfirmReachability,
}

#[derive(Clone, Debug)]
pub(super) struct RouteSearch<P: RouteProvider> {
    search: Search<P::Node, Vec3, P::Action>,
    endpoints: Endpoints<P::Node, P::Action>,
    pass: Pass,
    transient_blocker: bool,
}

impl<P: RouteProvider> RouteSearch<P> {
    pub(super) fn new(endpoints: Endpoints<P::Node, P::Action>) -> Self {
        Self {
            search: Search::new(node(endpoints.start)),
            endpoints,
            pass: Pass::AvoidActors,
            transient_blocker: false,
        }
    }
}

fn node<N>(location: Location<N>) -> Node<N, Vec3> {
    Node {
        key: location.node,
        payload: location.position,
    }
}

struct Routes<'a, P: RouteProvider> {
    nav: &'a mut Navigation<P>,
    world: &'a dyn WorldView,
    profile: P::Profile,
    actor: Option<u64>,
    knowledge: &'a mut Knowledge<P::Node>,
    revision: u64,
    endpoints: &'a Endpoints<P::Node, P::Action>,
    pass: &'a mut Pass,
    transient_blocker: &'a mut bool,
}

impl<P: RouteProvider> Domain<P::Node, Vec3, P::Action> for Routes<'_, P> {
    type Error = &'static str;

    fn is_goal(&self, state: &Node<P::Node, Vec3>) -> bool {
        state.key == self.endpoints.goal
    }

    fn heuristic(&self, state: &Node<P::Node, Vec3>) -> u64 {
        self.nav.provider.heuristic(state.key, self.endpoints.goal)
    }

    fn expand(
        &mut self,
        state: &Node<P::Node, Vec3>,
        out: &mut Vec<Transition<P::Node, Vec3, P::Action>>,
    ) -> Result<(), Self::Error> {
        let from = Location {
            node: state.key,
            position: state.payload,
        };
        let provider = &mut self.nav.provider;
        let edges = provider.neighbors(self.world, self.profile, from, &mut self.nav.stats);
        // Validate even edges that might later be filtered out by occupancy.
        if edges.len() > 64
            || edges
                .iter()
                .any(|e| e.cost == 0 || !e.destination.position.finite())
        {
            return Err("invalid route connections");
        }
        let approach = provider.goal_approach_radius(self.profile);
        for edge in edges {
            self.knowledge.learn(self.revision, edge.destination.node);
            if *self.pass == Pass::AvoidActors
                && !(approach.is_finite()
                    && approach > 0.
                    && distance(edge.destination.position, self.endpoints.last.position)
                        <= approach)
                && !provider.connection_clear(self.world, self.profile, self.actor, from, &edge)
            {
                *self.transient_blocker = true;
                continue;
            }
            out.push(Transition {
                destination: node(edge.destination),
                action: edge.action,
                cost: edge.cost,
            });
        }
        Ok(())
    }
}

impl<P: RouteProvider> Navigation<P> {
    pub(super) fn advance_search(
        &mut self,
        world: &dyn WorldView,
        agent: &mut Agent<P>,
        revision: u64,
        budget: usize,
    ) {
        if budget == 0 {
            return;
        }
        let State::Searching(active) = &mut agent.state else {
            return;
        };
        let active = Arc::make_mut(active);
        let endpoints = &active.endpoints;
        let mut routes = Routes {
            nav: self,
            world,
            profile: agent.profile,
            actor: agent.actor,
            knowledge: &mut agent.knowledge,
            revision,
            endpoints,
            pass: &mut active.pass,
            transient_blocker: &mut active.transient_blocker,
        };
        // Both passes share one budget. As before, switching passes takes a
        // slice, and a diagnostic path is never handed to the executor.
        for _ in 0..budget.min(4096) {
            if active.search.progress() == Progress::Exhausted {
                if *routes.pass == Pass::AvoidActors && *routes.transient_blocker {
                    *routes.pass = Pass::ConfirmReachability;
                    active.search = Search::new(node(endpoints.start));
                    continue;
                }
                agent.state = State::Unreachable;
                return;
            }
            if active.search.expanded() == 0 {
                routes.knowledge.learn(revision, endpoints.start.node);
            }
            let before = active.search.expanded();
            let progress = active.search.advance(&mut routes, 1);
            routes.nav.stats.expanded += active.search.expanded() - before;
            agent.state = match progress {
                Err(_) => State::Failed,
                Ok(Progress::Pending | Progress::Exhausted) => continue,
                Ok(Progress::Found) if *routes.pass == Pass::ConfirmReachability => State::Blocked,
                Ok(Progress::Found) => {
                    let plan = active.search.plan().expect("completed search");
                    let mut steps = Vec::with_capacity(plan.steps.len() + 2);
                    steps.push(endpoints.first);
                    steps.extend(plan.steps.into_iter().map(|edge| Waypoint {
                        position: edge.destination.payload,
                        action: edge.action,
                    }));
                    steps.push(endpoints.last);
                    State::Route {
                        steps: steps.into(),
                        next: 0,
                        refined: false,
                    }
                }
            };
            return;
        }
    }
}
