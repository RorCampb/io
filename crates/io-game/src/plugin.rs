//! Statically linked, trusted Rust plugins. No dynamic loader or untyped message bus.
use io_types::{Rotation, Vec3};
use io_world::{
    Collider, CommandError, CommandOutcome, Item, PhysicsBody, PhysicsStats, Space, World,
    WorldCommand, WorldView,
};
use std::collections::VecDeque;
use std::fmt::Debug;
use std::ops::Deref;

pub const EVENT_CAPACITY: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: &'static str,
    pub version: u32,
}
impl PluginInfo {
    pub const API_VERSION: u32 = 1;

    /// Declare a plugin built against this version of the framework.
    pub const fn new(id: &'static str) -> Self {
        Self {
            id,
            version: Self::API_VERSION,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameworkError {
    InvalidPlugin,
    InvalidTimestep,
    InvalidActiveItem,
}

#[derive(Clone, Copy, Debug)]
pub struct Tick {
    seconds: f32,
}
impl Tick {
    /// Composed services can check raw durations without minting a host tick.
    pub fn is_valid_duration(seconds: impl Into<f64>) -> bool {
        let seconds = seconds.into();
        seconds > 0. && seconds <= f64::from(io_world::MAX_PHYSICS_STEP_SECONDS)
    }

    pub fn seconds(self) -> f32 {
        self.seconds
    }
}

/// Read-only world access plus checked operations; no mutable Items or simulation stepping.
pub struct PluginWorld<'a, E> {
    world: &'a mut World,
    events: &'a mut VecDeque<PluginEvent<E>>,
    sequence: &'a mut u64,
    dropped: &'a mut u64,
}

#[derive(Clone, Debug)]
pub struct PluginEvent<E> {
    pub sequence: u64,
    pub payload: E,
}

impl<E> PluginWorld<'_, E> {
    /// Publish validated lighting without giving a plugin mutable world access.
    pub fn set_lighting(&mut self, lighting: io_world::Lighting) {
        self.world.set_lighting(lighting);
    }
    pub fn unbind_joint_attachment(&mut self, child: u64) -> bool {
        self.world.unbind_joint_attachment(child)
    }
    pub fn bind_joint_attachment(&mut self, child: u64, binding: io_world::JointAttachment) -> Result<(), io_types::pose::PoseError> {
        self.world.bind_joint_attachment(child, binding)
    }
    pub fn animation_time(&self) -> f64 {
        self.world.animation_time()
    }
    pub fn register_pose_writer(
        &mut self,
        skeleton: std::sync::Arc<io_types::pose::Skeleton>,
    ) -> Result<io_world::AnimatorHandle, io_types::pose::PoseError> {
        self.world.register_pose_writer(skeleton)
    }
    pub fn register_animator<S>(
        &mut self,
        skeleton: std::sync::Arc<io_types::pose::Skeleton>,
        stage: S,
    ) -> Result<io_world::AnimatorHandle, io_types::pose::PoseError>
    where
        S: for<'w, 'b> io_types::stage::Stage<
                io_world::AnimationInput<'w, 'b>,
                Output = io_types::pose::PoseFrame<'b>,
                Error = io_types::pose::PoseError,
            > + Send
            + 'static,
    {
        self.world.register_animator(skeleton, stage)
    }
    pub fn bind_animator(
        &mut self,
        source: io_world::AnimatorHandle,
        item: u64,
    ) -> Result<io_world::AnimationBinding, io_types::pose::PoseError> {
        self.world.bind_animator(source, item)
    }
    pub fn unbind_animator(
        &mut self,
        binding: io_world::AnimationBinding,
    ) -> Result<(), io_types::pose::PoseError> {
        self.world.unbind_animator(binding)
    }
    pub fn unregister_animator(
        &mut self,
        source: io_world::AnimatorHandle,
    ) -> Result<(), io_types::pose::PoseError> {
        self.world.unregister_animator(source)
    }
    pub fn publish_pose(
        &mut self,
        binding: io_world::AnimationBinding,
        frame: io_types::pose::PoseFrame<'_>,
    ) -> Result<(), io_types::pose::PoseError> {
        self.world.publish_pose(binding, frame)
    }
    /// Immutable owned publication for deferred work. No solver or mutation access.
    pub fn snapshot(&self) -> io_world::WorldSnapshot {
        self.world.snapshot()
    }
    pub fn set_character_height(&mut self, target: u64, height: f32) -> bool {
        self.world.set_character_height(target, height)
    }
    pub fn set_animation(&mut self, target: u64, state: io_world::AnimationState) -> bool {
        self.world.set_animation(target, state)
    }
    pub fn apply(&mut self, command: WorldCommand) -> CommandOutcome {
        self.world.apply_command(command)
    }
    pub fn restore_durability(&mut self, target: u64, amount: u32) -> bool {
        self.world.restore_durability(target, amount)
    }
    /// Caller-resolved movement. Updates membership from the accepted segment;
    /// collision checks remain the caller's responsibility.
    pub fn place(
        &mut self,
        target: u64,
        anchor: Vec3,
        rotation: Rotation,
    ) -> Result<(), CommandError> {
        let item = self.world.item(target).ok_or(CommandError::UnknownItem)?;
        if item.physics_body.is_some() || item.motion.is_some() {
            return Err(CommandError::WrongBodyKind);
        }
        if self.world.set_pose_3d(target, anchor, rotation) {
            Ok(())
        } else {
            Err(CommandError::InvalidValue)
        }
    }
    pub fn attach_dynamic_body(
        &mut self,
        target: u64,
        body: PhysicsBody,
        collider: Collider,
        impulse: Vec3,
        point: Vec3,
    ) -> Result<(), String> {
        self.world
            .attach_dynamic_body(target, body, collider, impulse, point)
    }
    /// Bounded presentation/history stream, not a reliable command transport.
    pub fn emit(&mut self, payload: E) {
        let Some(next) = self.sequence.checked_add(1) else {
            *self.dropped = self.dropped.saturating_add(1);
            return;
        };
        if self.events.len() == EVENT_CAPACITY {
            self.events.pop_front();
            *self.dropped = self.dropped.saturating_add(1);
        }
        *self.sequence = next;
        self.events.push_back(PluginEvent {
            sequence: *self.sequence,
            payload,
        });
    }
}

impl<E> WorldView for PluginWorld<'_, E> {
    fn lighting(&self) -> Option<&io_world::Lighting> { Some(self.world.lighting()) }
    fn query_lights(&self, center: Vec3, radius: f32) -> Vec<usize> {
        self.world.lighting().query(center, radius)
    }
    fn pose(&self, item: u64) -> Option<&io_world::PosePublication> {
        self.world.pose(item)
    }
    fn animation_error(&self) -> Option<&(u64, io_types::pose::PoseError)> {
        self.world.animation_error()
    }
    fn changes(&self) -> Option<&io_world::ChangeLog> {
        Some(self.world.changes())
    }
    fn portals(&self) -> &[io_world::Portal] {
        self.world.portals()
    }
    fn space_location(&self, id: u64) -> Option<io_world::SpaceLocation> {
        self.world.space_location(id)
    }
    fn interiors(&self) -> &[io_world::Interior] {
        self.world.interiors()
    }
    fn terrain(&self) -> Option<&io_world::HeightField> {
        self.world.terrain()
    }
    fn space(&self) -> &Space {
        self.world.space()
    }
    fn items(&self) -> &io_world::ItemStore {
        self.world.items()
    }
    fn item(&self, id: u64) -> Option<&Item> {
        self.world.item(id)
    }
    fn query(&self, center: Vec3, radius: f32) -> Vec<usize> {
        self.world.query(center, radius)
    }
    fn query_physical(&self, center: Vec3, radius: f32) -> Vec<usize> {
        self.world.query_physical(center, radius)
    }
    fn revision(&self) -> u64 {
        self.world.revision()
    }
    fn spatial_revision(&self) -> u64 {
        self.world.spatial_revision()
    }
    fn navigation_revision(&self) -> u64 {
        self.world.navigation_revision()
    }
    fn physics_stats(&self) -> PhysicsStats {
        self.world.physics_stats()
    }
    fn physics_error(&self) -> Option<&str> {
        self.world.physics_error()
    }
}

/// One authoritative mode plugin per session. Plugins can compose their own rule modules.
/// Associated enums are the plugin's contract; adding one never extends an engine enum.
pub trait GamePlugin: Clone + Debug + Send + Sync + 'static {
    type Command: Send + 'static;
    type Event: Clone + Debug + Send + Sync + 'static;
    type Error: From<FrameworkError>;
    fn info(&self) -> PluginInfo;
    fn validate(&self, world: &dyn WorldView) -> Result<(), Self::Error>;
    fn active_items(&self) -> Vec<u64> {
        vec![]
    }
    fn command(
        &mut self,
        world: &mut PluginWorld<'_, Self::Event>,
        command: Self::Command,
    ) -> Result<(), Self::Error>;
    /// Submit physics targets/forces before integration; inspect actual results in update.
    fn before_step(
        &mut self,
        _world: &mut PluginWorld<'_, Self::Event>,
        _tick: Tick,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    /// Runs after the host's single world step. dt is validated and independent of rendering.
    fn update(
        &mut self,
        world: &mut PluginWorld<'_, Self::Event>,
        tick: Tick,
    ) -> Result<(), Self::Error>;
}

#[derive(Clone, Debug)]
pub struct Session<P: GamePlugin> {
    plugin: P,
    events: VecDeque<PluginEvent<P::Event>>,
    sequence: u64,
    dropped: u64,
}
impl<P: GamePlugin + Default> Default for Session<P> {
    fn default() -> Self {
        Self {
            plugin: P::default(),
            events: VecDeque::new(),
            sequence: 0,
            dropped: 0,
        }
    }
}
impl<P: GamePlugin> Deref for Session<P> {
    type Target = P;
    fn deref(&self) -> &P {
        &self.plugin
    }
}
impl<P: GamePlugin> Session<P> {
    fn validate_info(plugin: &P) -> Result<(), P::Error> {
        let info = plugin.info();
        if info.version != PluginInfo::API_VERSION
            || info.id.is_empty()
            || info.id.len() > 64
            || !info
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(FrameworkError::InvalidPlugin.into());
        }
        Ok(())
    }
    pub fn register(plugin: P, world: &dyn WorldView) -> Result<Self, P::Error> {
        Self::validate_info(&plugin)?;
        plugin.validate(world)?;
        Ok(Self {
            plugin,
            events: VecDeque::new(),
            sequence: 0,
            dropped: 0,
        })
    }
    pub fn events(&self) -> &VecDeque<PluginEvent<P::Event>> {
        &self.events
    }
    pub fn dropped_events(&self) -> u64 {
        self.dropped
    }
    pub fn command(&mut self, world: &mut World, command: P::Command) -> Result<(), P::Error> {
        Self::validate_info(&self.plugin)?;
        self.plugin.validate(world)?;
        self.plugin.command(
            &mut PluginWorld {
                world,
                events: &mut self.events,
                sequence: &mut self.sequence,
                dropped: &mut self.dropped,
            },
            command,
        )
    }
    pub fn step(&mut self, world: &mut World, active: &[usize], dt: f32) -> Result<(), P::Error> {
        if !Tick::is_valid_duration(dt) {
            return Err(FrameworkError::InvalidTimestep.into());
        }
        Self::validate_info(&self.plugin)?;
        self.plugin.validate(world)?;
        if active.iter().any(|&i| i >= world.items().len()) {
            return Err(FrameworkError::InvalidActiveItem.into());
        }
        let required: std::collections::BTreeSet<_> =
            self.plugin.active_items().into_iter().collect();
        let mut selected = active.to_vec();
        let mut found = 0;
        for (i, item) in world.items().iter().enumerate() {
            if required.contains(&item.id) {
                selected.push(i);
                found += 1;
            }
        }
        if found != required.len() {
            return Err(FrameworkError::InvalidActiveItem.into());
        }
        selected.sort_unstable();
        selected.dedup();
        let tick = Tick { seconds: dt };
        self.plugin.before_step(
            &mut PluginWorld {
                world,
                events: &mut self.events,
                sequence: &mut self.sequence,
                dropped: &mut self.dropped,
            },
            tick,
        )?;
        let mut result = Ok(());
        world.simulate_with(&selected, dt, |world| {
            result = self.plugin.update(
                &mut PluginWorld {
                    world,
                    events: &mut self.events,
                    sequence: &mut self.sequence,
                    dropped: &mut self.dropped,
                },
                tick,
            );
        });
        result
    }
}
