#![deny(unsafe_op_in_unsafe_fn)]
#[cfg(test)]
mod animation_tests;
mod app;
mod appearance;
#[cfg(test)]
mod attention_tests;
#[cfg(test)]
mod benchmark;
mod camera;
mod camera_boom;
mod camera_envelope;
mod camera_guides;
mod camera_projection;
mod camera_rig;
mod camera_slide;
mod camera_steering;
mod config;
#[cfg(test)]
mod combat_tests;
mod contact_diagnostics_report;
mod demo;
mod editor;
mod game;
mod joint_guides;
mod model;
mod palm_light;
mod native_workbench;
#[cfg(test)]
mod package_tests;
mod physics_benchmark;
mod physics_config;
#[cfg(test)]
mod portal_camera_tests;
mod reaction_demo;
#[cfg(test)]
mod traversal_tests;
#[cfg(test)]
mod village_tests;
pub use contact_diagnostics_report::ContactReport;
pub use physics_benchmark::{
    benchmark_physics, benchmark_physics_with_diagnostics, PhysicsBenchmark,
};
mod projection;
pub mod timing;
pub mod scene_workbench;
#[cfg(test)]
mod variant_tests;
pub mod worker;
mod worker_probe;
pub use worker_probe::{probe_worker, WorkerProbe};
#[cfg(feature = "snapshot-profiling")]
pub use worker_probe::probe_worker_profiled;

use app::{Action, App, CameraId};
pub use io_types::Vec3 as IoVec3;
use io_world::Axis;
pub use projection::Instance as IoInstance;
use std::ptr;

#[derive(Debug, serde::Serialize)]
pub struct ValidationReport {
    pub meshes: usize,
    pub appearances: usize,
    pub items: usize,
}

pub fn validate_scene(path: &std::path::Path) -> Result<ValidationReport, String> {
    let library = model::ModelLibrary::load(path)?;
    let world = demo::world(&library)?;
    let game = demo::game(&library, &world)?;
    if library.config.palm_light {
        palm_light::PalmLight::bind(game.traversal().ok_or("missing caster")?, &world, &library)?;
    }
    Ok(ValidationReport {
        meshes: library.models.len(),
        appearances: library.config.appearances.len(),
        items: world.items().len(),
    })
}

pub fn validate_package(path: &std::path::Path) -> Result<ValidationReport, String> {
    let config = config::SceneConfig {
        palm_light: false,
        physical_reactions: None,
        interiors: Vec::new(),
        traversal: None,
        portals: Vec::new(),
        exploration: None,
        terrain: None,
        lighting: None,
        game: None,
        simulation: timing::SimulationTiming::default(),
        physics: crate::physics_config::PhysicsConfig::default(),
        version: 1,
        dimensions: [1.; 3],
        origin: [0.; 3],
        camera: config::CameraConfig {
            rigs: None,
            orbit: None,
            interior: None,
            projection: camera::Projection::default(),
            coverage: camera::RenderCoverage::Radius,
            target: [0.; 3],
            zoom: 1.,
            follow: None,
            render_distance: 120.,
        },
        packages: vec![config::PackageImport {
            namespace: "package".into(),
            file: path.to_owned(),
        }],
        assets: Vec::new(),
        appearances: Vec::new(),
        items: Vec::new(),
    };
    let library = model::ModelLibrary::from_config(config, std::path::Path::new("."))?;
    Ok(ValidationReport {
        meshes: library.models.len(),
        appearances: library.config.appearances.len(),
        items: 0,
    })
}

pub struct IoApp {
    state: App,
    workbench: Option<native_workbench::Workbench>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct IoDamageText {
    pub x: f32,
    pub y: f32,
    pub alpha: f32,
    pub amount: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct IoProjectileView {
    pub position: IoVec3,
    pub radius: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct IoWorldMeter {
    pub x: f32,
    pub y: f32,
    pub value: f32,
    pub width: f32,
    pub color: [f32; 3],
    pub label: [u8; 24],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IoWorldCaption {
    pub x: f32,
    pub y: f32,
    pub speaking: u32,
    pub title: [u8; 32],
    pub text: [u8; 48],
}
#[repr(C)]
pub struct IoGameView {
    pub selected_item: u64,
    pub enabled: u32,
    pub free_movement: u32,
    pub line_count: u32,
    pub damage_count: u32,
    pub lines: [[u8; 64]; 12],
    pub damage: [IoDamageText; 16],
    pub projectile_count: u32,
    pub aim_crosshair: u32,
    pub aim_x: f32,
    pub aim_y: f32,
    pub projectiles: [IoProjectileView; 4],
    pub meter_count: u32,
    pub pointer_aim: u32,
    pub meters: [IoWorldMeter; 1024],
    pub caption_count: u32,
    pub captions: [IoWorldCaption; 8],
}

#[repr(C)]
#[derive(Default)]
pub struct IoControlState {
    pub enabled: u32,
    pub free_movement: u32,
    pub pointer_aim: u32,
}

impl IoApp {
    fn control_state(&self) -> IoControlState {
        let game = self.state.game();
        IoControlState {
            enabled: u32::from(game.enabled()),
            free_movement: u32::from(matches!(
                game.phase(),
                io_encounter::Phase::Exploration | io_encounter::Phase::Movement { .. }
            )),
            pointer_aim: u32::from(self.state.pointer_aim_active()),
        }
    }
}

/// # Safety
/// The app must be null or live without concurrent mutation.
#[no_mangle]
pub unsafe extern "C" fn io_app_control_state(app: *const IoApp) -> IoControlState {
    unsafe { app.as_ref() }.map_or_else(IoControlState::default, IoApp::control_state)
}

/// Owned presentation text only; rules and validation remain in io-game.
/// # Safety
/// app must be null or live without concurrent mutation; out must be separately writable.
#[no_mangle]
pub unsafe extern "C" fn io_app_game_view(app: *const IoApp, out: *mut IoGameView) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    *out = IoGameView {
        selected_item: 0,
        enabled: 0,
        free_movement: 0,
        line_count: 0,
        lines: [[0; 64]; 12],
        damage_count: 0,
        damage: [IoDamageText::default(); 16],
        projectile_count: 0,
        aim_crosshair: 0,
        aim_x: 0.,
        aim_y: 0.,
        projectiles: [IoProjectileView::default(); 4],
        meter_count: 0,
        pointer_aim: 0,
        meters: [IoWorldMeter::default(); 1024],
        caption_count: 0,
        captions: [IoWorldCaption {
            x: 0., y: 0., speaking: 0, title: [0; 32], text: [0; 48],
        }; 8],
    };
    let Some(app) = (unsafe { app.as_ref() }) else {
        return false;
    };
    let game = app.state.game();
    let controls = app.control_state();
    out.pointer_aim = controls.pointer_aim;
    out.enabled = controls.enabled;
    out.free_movement = controls.free_movement;
    if let Some((x, y)) = app.state.combat_reticle() {
        out.aim_crosshair = 1;
        out.aim_x = x;
        out.aim_y = y;
    }
    out.selected_item = app.state.controlled_actor().unwrap_or(0);
    if let Some(traversal) = game.traversal() {
        out.selected_item = traversal.player();
    }
    for (index, text) in app.state.game_lines().into_iter().take(12).enumerate() {
        for (dest, byte) in out.lines[index].iter_mut().take(63).zip(text.bytes()) {
            *dest = if byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b' ' | b'-'
                        | b'.'
                        | b'['
                        | b']'
                        | b','
                        | b'\''
                        | b'"'
                        | b':'
                        | b';'
                        | b'!'
                        | b'?'
                        | b'/'
                        | b'('
                        | b')'
                ) {
                byte
            } else {
                b' '
            };
        }
        out.line_count += 1;
    }
    if let Some(camera) = app.state.camera(app.state.active_camera()) {
        if let Some(traversal) = game.traversal() {
            if let Some(village) = traversal.village_life() {
                let view = camera.view();
                let mut nearby = village.residents().filter_map(|r| {
                    if village.phase().service() && r.speech.is_none() && !r.in_combat {
                        return None;
                    }
                    let anchor = app.state.item_label_anchor(r.actor)?;
                    let d = anchor - view.target;
                    let range = if r.partner.is_some() { 16. } else { 10. };
                    let (x, y) = camera.project(anchor)?;
                    if d.dot(d) > range * range || x < 0. || x > view.width || y < 0. || y > view.height {
                        return None;
                    }
                    Some((r, x, y, d.dot(d)))
                }).collect::<Vec<_>>();
                nearby.sort_by(|a,b| a.0.speech.is_none().cmp(&b.0.speech.is_none())
                    .then_with(|| a.3.total_cmp(&b.3)));
                for (r, x, y, _) in nearby {
                    if out.caption_count as usize == out.captions.len() { break; }
                    if !io_world::line_of_sight(app.state.world(), traversal.player(), r.actor).unwrap_or(false) {
                        continue;
                    }
                    let caption = &mut out.captions[out.caption_count as usize];
                    caption.x = x;
                    caption.y = y;
                    caption.speaking = u32::from(r.speech.is_some());
                    let role = if r.vendor { " (vendor)" } else if r.social && r.friendship >= 2 { " (friend)" } else { "" };
                    let title = format!("{} / {:?}{}", r.name, r.job, role);
                    for (dst, src) in caption.title[..31].iter_mut().zip(title.bytes()) { *dst = src; }
                    let text = r.speech.unwrap_or(r.activity);
                    for (dst, src) in caption.text[..47].iter_mut().zip(text.bytes()) { *dst = src; }
                    out.caption_count += 1;
                }
            }
            let squad = traversal.battle_diagnostics();
            for (i, track) in traversal
                .observations()
                .iter()
                .take(out.meters.len() / 2)
                .enumerate()
            {
                let associated = if squad.is_empty() {
                    track.target()
                } else {
                    track.observer()
                };
                let Some(anchor) = app.state.item_label_anchor(associated) else {
                    continue;
                };
                let Some((x, y)) = camera.project(anchor) else {
                    continue;
                };
                let Some((edge, _)) = camera.project(anchor + camera.basis().0.scaled(1.4)) else {
                    continue;
                };
                let width = (edge - x).abs();
                if width < 5. {
                    continue;
                }
                let stack = if squad.is_empty() {
                    traversal.observations()[..i]
                        .iter()
                        .filter(|t| t.target() == track.target())
                        .count()
                } else {
                    0
                };
                let rows = [
                    (
                        format!(
                            "{} ATTENTION",
                            track.label().chars().take(12).collect::<String>()
                        ),
                        track.attention(),
                        [1., 0.83, 0.2],
                    ),
                    ("FOCUS".into(), track.evidence(), [0.25, 0.85, 1.]),
                ];
                for (row, (label, value, color)) in rows.into_iter().enumerate() {
                    let mut meter = IoWorldMeter {
                        x,
                        y: y - width * (0.5 + stack as f32 * 0.5) + row as f32 * width * 0.24,
                        value,
                        width,
                        color,
                        ..Default::default()
                    };
                    for (dest, byte) in meter.label.iter_mut().take(23).zip(label.bytes()) {
                        *dest = if byte.is_ascii_alphanumeric() || byte == b' ' {
                            byte.to_ascii_uppercase()
                        } else {
                            b' '
                        };
                    }
                    out.meters[out.meter_count as usize] = meter;
                    out.meter_count += 1;
                }
            }
            for (actor, evidence, attention) in traversal.obstacle_meters() {
                if out.meter_count as usize + 2 > out.meters.len() {
                    break;
                }
                let Some(anchor) = app.state.item_label_anchor(actor) else {
                    continue;
                };
                let Some((x, y)) = camera.project(anchor) else {
                    continue;
                };
                let Some((edge, _)) = camera.project(anchor + camera.basis().0.scaled(1.4)) else {
                    continue;
                };
                let width = (edge - x).abs();
                if width < 5. {
                    continue;
                }
                for (row, (value, color, label)) in [
                    (evidence, [0.25, 0.85, 1.], b'E'),
                    (attention, [1., 0.83, 0.2], b'A'),
                ]
                .into_iter()
                .enumerate()
                {
                    let mut meter = IoWorldMeter {
                        x,
                        y: y - width * 0.5 + row as f32 * width * 0.24,
                        width,
                        value,
                        color,
                        ..Default::default()
                    };
                    meter.label[0] = label;
                    out.meters[out.meter_count as usize] = meter;
                    out.meter_count += 1;
                }
            }
        }
        for hit in game.damage_numbers().iter().rev().take(16) {
            let age = (game.time() - hit.created_at) as f32;
            if let Some((x, y)) = camera.project(hit.position) {
                out.damage[out.damage_count as usize] = IoDamageText {
                    x,
                    y: y - age * 24.,
                    alpha: (1.5 - age).clamp(0., 1.),
                    amount: hit.amount,
                };
                out.damage_count += 1;
            }
        }
    }
    if let io_encounter::Phase::Resolving {
        resolution: projectile,
        ..
    } = game.phase()
    {
        for i in 0..4 {
            let t = i as f32 / 3.;
            out.projectiles[i] = IoProjectileView {
                position: projectile.position
                    + (projectile.previous_position - projectile.position).scaled(t),
                radius: 0.16 * (1. - 0.6 * t),
            };
        }
        out.projectile_count = 4;
    }
    if let Some(traversal) = game.traversal() {
        for d in traversal.dodge_diagnostics().iter().take(4) {
            out.selected_item = d.threat.target;
            if out.projectile_count >= 4 {
                break;
            }
            let height = if d.outcome == io_playground::DodgeOutcome::Pending {
                0.15 + 3. * (d.remaining / 0.3).min(1.)
            } else {
                0.15
            };
            out.projectiles[out.projectile_count as usize] = IoProjectileView {
                position: d.threat.impact + io_types::Vec3::new(0., 0., height),
                radius: if d.outcome == io_playground::DodgeOutcome::Pending {
                    0.2
                } else {
                    d.threat.radius
                },
            };
            out.projectile_count += 1;
        }
    }
    true
}

/// 1 start, 2 screen-relative move, 3 select ability, 4 pass, 5 target, 6 player,
/// 7 click target (logical pixels), 8 orbit. Attacks only execute on target clicks.
/// Worker mode returns queue acceptance, not eventual rule acceptance.
/// # Safety
/// app must be null or exclusively owned on its calling thread.
#[no_mangle]
pub unsafe extern "C" fn io_app_game_action(
    app: *mut IoApp,
    kind: u32,
    slot: u32,
    x: f32,
    y: f32,
) -> bool {
    if !(1..=17).contains(&kind) || !x.is_finite() || !y.is_finite() {
        return false;
    }
    unsafe { app.as_mut() }.is_some_and(|a| a.state.game_action(kind, slot, x, y))
}
#[repr(C)]
#[derive(Default)]
pub struct IoAttentionSettings {
    pub observer: u64,
    pub target: u64,
    pub fov_degrees: f32,
    pub notice_attention: f32,
    pub has_pursuit: u32,
}
/// Read applied settings from the latest simulation publication.
/// # Safety
/// app must be null or live; out must be separately writable.
#[no_mangle]
pub unsafe extern "C" fn io_app_attention_settings(
    app: *const IoApp,
    index: u32,
    out: *mut IoAttentionSettings,
) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    *out = IoAttentionSettings::default();
    let Some(app) = (unsafe { app.as_ref() }) else {
        return false;
    };
    let Some((settings, has_pursuit)) = app
        .state
        .game()
        .traversal()
        .and_then(|t| t.attention_settings(index as usize))
    else {
        return false;
    };
    *out = IoAttentionSettings {
        observer: settings.observer,
        target: settings.target,
        fov_degrees: settings.fov_degrees,
        notice_attention: settings.notice_attention,
        has_pursuit: u32::from(has_pursuit),
    };
    true
}
/// Queue acceptance in worker mode; read settings to observe applied values.
/// # Safety
/// app must be null or exclusively owned on its calling thread.
#[no_mangle]
pub unsafe extern "C" fn io_app_tune_attention(
    app: *mut IoApp,
    observer: u64,
    target: u64,
    fov_degrees: f32,
    notice_attention: f32,
) -> bool {
    unsafe { app.as_mut() }.is_some_and(|app| {
        app.state.tune_attention(io_playground::AttentionSettings {
            observer,
            target,
            fov_degrees,
            notice_attention,
        })
    })
}
#[repr(C)]
#[derive(Default)]
pub struct IoWorkerStats {
    pub tick: u64,
    pub overruns: u64,
    pub simulation_ms: f64,
    pub snapshot_ms: f64,
    pub snapshot_age_ms: f64,
    pub status: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IoAction {
    pub kind: u32,
    pub x: f32,
    pub y: f32,
    pub delta: i32,
}
impl IoAction {
    fn decode(self) -> Option<Action> {
        Some(match self.kind {
            1 => Action::Orbit {
                yaw: self.x,
                pitch: self.y,
            },
            2 => Action::Zoom { steps: self.x },
            3 => Action::ResetView,
            4 => Action::ResizeAxis {
                axis: Axis::A,
                delta: self.delta,
            },
            5 => Action::ResizeAxis {
                axis: Axis::B,
                delta: self.delta,
            },
            6 => Action::ResizeAxis {
                axis: Axis::C,
                delta: self.delta,
            },
            7 => Action::NewCamera,
            8 => Action::NextCamera,
            9 => Action::Pan {
                dx: self.x,
                dy: self.y,
            },
            10 => Action::Distance { steps: self.x },
            11 => Action::ToggleFollow,
            12 => Action::ToggleGrid,
            _ => return None,
        })
    }
}
#[repr(C)]
pub struct IoFrame {
    pub instances: *const IoInstance,
    pub instance_count: usize,
    pub grid: *const IoVec3,
    pub grid_vertex_count: usize,
    pub clip_from_world: [f32; 16],
    pub serial: u64,
    pub world_items: u64,
    pub candidates: u64,
    pub active_simulations: u64,
    pub target: IoVec3,
    pub render_distance: f32,
    pub joint_matrices: *const f32,
    pub joint_count: usize,
    pub guide_ends: [usize; 3],
    pub texture_demand: *const u32,
    pub texture_demand_count: usize,
    pub ledger_source: u64,
    pub proposals: *const projection::RenderProposal,
    pub lights: *const projection::RenderLight,
    pub light_count: usize,
    pub light_tiles: *const u32,
    pub light_tile_words: usize,
    pub light_tile_columns: u32,
    pub light_tile_rows: u32,
    pub light_viewport: [f32; 2],
    pub grass_grid: *const f32,
    pub grass_grid_count: usize,
    pub grass_grid_mapping: [f32; 4],
    pub ambient_light: [f32; 3],
    pub lighting_view_target: [f32; 3],
    pub lighting_view_forward_convergence: [f32; 4],
    pub shadow_instances: *const IoInstance,
    pub shadow_instance_count: usize,
    pub shadow_joint_matrices: *const f32,
    pub shadow_joint_count: usize,
    pub shadow_clip_from_world: [f32; 16],
    pub shadow_light_index: i32,
    pub instance_updates: projection::InstanceUpdates,
}
impl Default for IoFrame {
    fn default() -> Self {
        Self {
            instances: ptr::null(),
            instance_count: 0,
            grid: ptr::null(),
            grid_vertex_count: 0,
            clip_from_world: [0.; 16],
            serial: 0,
            world_items: 0,
            candidates: 0,
            active_simulations: 0,
            target: IoVec3::default(),
            render_distance: 0.,
            joint_matrices: ptr::null(),
            joint_count: 0,
            guide_ends: [0; 3],
            texture_demand: ptr::null(),
            texture_demand_count: 0,
            ledger_source: 0,
            proposals: ptr::null(),
            lights: ptr::null(),
            light_count: 0,
            light_tiles: ptr::null(),
            light_tile_words: 0,
            light_tile_columns: 0,
            light_tile_rows: 0,
            light_viewport: [0.; 2],
            grass_grid: ptr::null(),
            grass_grid_count: 0,
            grass_grid_mapping: [0.;4],
            ambient_light: [0.3; 3],
            lighting_view_target: [0.; 3],
            lighting_view_forward_convergence: [0., -1., 1., 0.],
            shadow_instances: ptr::null(),
            shadow_instance_count: 0,
            shadow_joint_matrices: ptr::null(),
            shadow_joint_count: 0,
            shadow_clip_from_world: [0.; 16],
            shadow_light_index: -1,
            instance_updates: Default::default(),
        }
    }
}
#[repr(C)]
pub struct IoModel {
    pub vertices: *const io_assets::Vertex,
    pub vertex_count: usize,
    pub indices: *const u32,
    pub index_count: usize,
    pub topology: u32,
    pub parts: *const io_assets::MaterialPart,
    pub part_count: usize,
    pub vegetation: u32,
}
impl Default for IoModel {
    fn default() -> Self {
        Self {
            vertices: ptr::null(),
            vertex_count: 0,
            indices: ptr::null(),
            index_count: 0,
            topology: 0,
            parts: ptr::null(),
            part_count: 0,
            vegetation: 0,
        }
    }
}
#[repr(C)]
#[derive(Default)]
pub struct IoItemState {
    pub id: u64,
    pub anchor: IoVec3,
    pub size: IoVec3,
    pub health: u32,
    pub simulated_ticks: u64,
}

#[no_mangle]
pub extern "C" fn io_app_new() -> *mut IoApp {
    match App::new() {
        Ok(state) => Box::into_raw(Box::new(IoApp { state, workbench: None })),
        Err(error) => {
            eprintln!("Scene load failed: {error}");
            ptr::null_mut()
        }
    }
}

/// Real-time worker mode. The returned handle still belongs to the calling thread.
#[no_mangle]
pub extern "C" fn io_app_new_realtime() -> *mut IoApp {
    match App::new_threaded() {
        Ok(state) => Box::into_raw(Box::new(IoApp { state, workbench: None })),
        Err(error) => {
            eprintln!("Worker startup failed: {error}");
            ptr::null_mut()
        }
    }
}

/// Returns the configured target rate, not measured worker throughput; null returns zero.
/// # Safety
/// app must be null or live with no concurrent mutation.
#[no_mangle]
pub unsafe extern "C" fn io_app_tick_hz(app: *const IoApp) -> u32 {
    unsafe { app.as_ref() }.map_or(0, |app| app.state.timing().tick_hz())
}

/// # Safety
/// app must be null or live with no concurrent mutation; out must be separately writable.
#[no_mangle]
pub unsafe extern "C" fn io_app_worker_stats(app: *const IoApp, out: *mut IoWorkerStats) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    *out = IoWorkerStats::default();
    let Some(worker) = (unsafe { app.as_ref() }).and_then(|a| a.state.worker()) else {
        return false;
    };
    let snapshot = &worker.current;
    *out = IoWorkerStats {
        tick: snapshot.tick,
        overruns: snapshot.overruns,
        simulation_ms: snapshot.simulation_ms,
        snapshot_ms: snapshot.snapshot_ms,
        snapshot_age_ms: snapshot.completed_at.elapsed().as_secs_f64() * 1000.,
        status: match worker.status() {
            worker::Status::Running => 1,
            worker::Status::Stopped => 2,
            worker::Status::PhysicsFailed => 3,
            worker::Status::Panicked => 4,
        },
    };
    true
}
/// # Safety
/// Pass null or a live, exclusively accessed app handle, exactly once.
#[no_mangle]
pub unsafe extern "C" fn io_app_free(app: *mut IoApp) {
    if !app.is_null() {
        unsafe {
            drop(Box::from_raw(app));
        }
    }
}
/// # Safety
/// A non-null app must be live and exclusively accessed.
#[no_mangle]
pub unsafe extern "C" fn io_app_dispatch(app: *mut IoApp, action: IoAction) -> bool {
    let Some(app) = (unsafe { app.as_mut() }) else {
        return false;
    };
    let Some(action) = action.decode() else {
        return false;
    };
    app.state.dispatch(action)
}
/// # Safety
/// app must be null or live and exclusively accessed. name must be null or a
/// readable, NUL-terminated string, with storage independent of the app.
#[no_mangle]
pub unsafe extern "C" fn io_app_set_visual_state(
    app: *mut IoApp,
    item_id: u64,
    name: *const std::ffi::c_char,
) -> bool {
    if name.is_null() {
        return false;
    }
    let Ok(name) = (unsafe { std::ffi::CStr::from_ptr(name) }).to_str() else {
        return false;
    };
    unsafe { app.as_mut() }.is_some_and(|a| a.state.set_visual_state(item_id, name))
}
/// # Safety
/// A non-null app must be live, with no concurrent mutation.
#[no_mangle]
pub unsafe extern "C" fn io_app_active_camera(app: *const IoApp) -> CameraId {
    unsafe { app.as_ref() }.map_or(0, |a| a.state.active_camera())
}
/// # Safety
/// A non-null app must be live and exclusively accessed.
#[no_mangle]
pub unsafe extern "C" fn io_app_create_camera(app: *mut IoApp) -> CameraId {
    unsafe { app.as_mut() }
        .and_then(|a| a.state.create_camera())
        .unwrap_or(0)
}
/// # Safety
/// A non-null app must be live and exclusively accessed.
#[no_mangle]
pub unsafe extern "C" fn io_app_select_camera(app: *mut IoApp, camera: CameraId) -> bool {
    unsafe { app.as_mut() }.is_some_and(|a| a.state.select_camera(camera))
}
/// # Safety
/// A non-null app must be live and exclusively accessed.
#[no_mangle]
pub unsafe extern "C" fn io_app_set_viewport(
    app: *mut IoApp,
    camera: CameraId,
    w: i32,
    h: i32,
) -> bool {
    unsafe { app.as_mut() }.is_some_and(|a| a.state.set_viewport(camera, w, h))
}
/// # Safety
/// A non-null app must be live and exclusively accessed.
#[no_mangle]
pub unsafe extern "C" fn io_app_set_camera_target(
    app: *mut IoApp,
    camera: CameraId,
    target: IoVec3,
) -> bool {
    unsafe { app.as_mut() }.is_some_and(|a| a.state.set_target(camera, target))
}
/// # Safety
/// A non-null app must be live and exclusively accessed.
#[no_mangle]
pub unsafe extern "C" fn io_app_set_render_distance(
    app: *mut IoApp,
    camera: CameraId,
    distance: f32,
) -> bool {
    unsafe { app.as_mut() }.is_some_and(|a| a.state.set_distance(camera, distance))
}
/// # Safety
/// A non-null app must be live and exclusively accessed. Consume borrowed frames before calling.
#[no_mangle]
pub unsafe extern "C" fn io_app_update(app: *mut IoApp, seconds: f32) {
    if let Some(app) = unsafe { app.as_mut() } {
        app.state.update(seconds);
    }
}
/// # Safety
/// app must be null or live and exclusively accessed; out must be null or separately writable.
/// Arrays are borrowed until the next mutable app call or free. Never free them from C.
#[no_mangle]
pub unsafe extern "C" fn io_app_frame(
    app: *mut IoApp,
    camera: CameraId,
    out: *mut IoFrame,
) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    *out = IoFrame::default();
    let Some(app) = (unsafe { app.as_mut() }) else {
        return false;
    };
    let Some(view) = app.state.camera(camera) else {
        return false;
    };
    let target = view.target();
    let render_distance = view.render_radius();
    let world_items = app.state.world().items().len() as u64;
    let active_simulations = app.state.active_count() as u64;
    let demand = app.state.texture_demand();
    let texture_demand = demand.as_ptr();
    let texture_demand_count = demand.len();
    let Some(frame) = app.state.frame(camera) else {
        return false;
    };
    *out = IoFrame {
        instances: frame.instances.as_ptr(),
        instance_count: frame.instances.len(),
        grid: frame.grid.as_ptr(),
        grid_vertex_count: frame.grid.len(),
        clip_from_world: frame.clip_from_world,
        serial: frame.serial,
        world_items,
        candidates: frame.candidate_count as u64,
        active_simulations,
        target,
        render_distance,
        joint_matrices: frame.joint_matrices.as_ptr().cast(),
        joint_count: frame.joint_matrices.len(),
        guide_ends: frame.guide_ends,
        texture_demand,
        texture_demand_count,
        ledger_source: frame.ledger_source,
        proposals: frame.proposals.as_ptr(),
        lights: frame.lights.as_ptr(),
        light_count: frame.lights.len(),
        light_tiles: frame.light_tiles.as_ptr(),
        light_tile_words: frame.light_tiles.len(),
        light_tile_columns: frame.light_tile_columns,
        light_tile_rows: frame.light_tile_rows,
        light_viewport: frame.light_viewport,
        grass_grid: frame.grass_grid.as_ptr().cast(),
        grass_grid_count: frame.grass_grid.len(),
        grass_grid_mapping: frame.grass_grid_mapping,
        ambient_light: frame.ambient,
        lighting_view_target: frame.view_target,
        lighting_view_forward_convergence: frame.view_forward_convergence,
        shadow_instances: frame.shadow_instances.as_ptr(),
        shadow_instance_count: frame.shadow_instances.len(),
        shadow_joint_matrices: frame.shadow_joints.as_ptr().cast(),
        shadow_joint_count: frame.shadow_joints.len(),
        shadow_clip_from_world: frame.shadow_matrix,
        shadow_light_index: frame.shadow_light,
        instance_updates: frame.updates,
    };
    true
}
/// # Safety
/// out must be null or writable. Returned model data are immutable and valid for the process lifetime.
#[no_mangle]
pub unsafe extern "C" fn io_model_get(id: u32, out: *mut IoModel) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    *out = IoModel::default();
    let Ok(library) = model::ModelLibrary::global() else { return false };
    let Some(mesh) = library.mesh(id) else { return false };
    let Some(parts) = id.checked_sub(1).and_then(|i| library.model_parts.get(i as usize)) else { return false };
    *out = IoModel {
        vertices: mesh.vertices().as_ptr(),
        vertex_count: mesh.vertices().len(),
        indices: mesh.indices().as_ptr(),
        index_count: mesh.indices().len(),
        topology: 4,
        parts: parts.as_ptr(),
        part_count: parts.len(),
        vegetation: u32::from(library.config.assets[(id - 1) as usize].vegetation),
    };
    true
}
#[repr(C)]
pub struct IoTexture {
    pub rgba: *const u8,
    pub byte_count: usize,
    pub width: u32, pub height: u32,
    pub wrap_s: u32, pub wrap_t: u32,
    pub min_filter: u32, pub mag_filter: u32, pub srgb: u32,
}
/// # Safety
/// out must be null or writable; returned pixels are borrowed for the process lifetime.
#[no_mangle]
pub unsafe extern "C" fn io_texture_get(id: u32, out: *mut IoTexture) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else { return false };
    *out = IoTexture { rgba: ptr::null(), byte_count: 0, width: 0, height: 0,
        wrap_s: 0, wrap_t: 0, min_filter: 0, mag_filter: 0, srgb: 0 };
    let Some(texture) = id.checked_sub(1).and_then(|i| model::ModelLibrary::global().ok()?.textures.get(i as usize)) else { return false };
    let image = &texture.image;
    *out = IoTexture { rgba: image.rgba.as_ptr(), byte_count: image.rgba.len(),
        width: image.width, height: image.height, wrap_s: image.wrap_s, wrap_t: image.wrap_t,
        min_filter: image.min_filter, mag_filter: image.mag_filter, srgb: u32::from(texture.srgb) };
    true
}
/// # Safety
/// app must be null or live with no concurrent mutation. out must be null or separately writable.
#[no_mangle]
pub unsafe extern "C" fn io_app_item_state(
    app: *const IoApp,
    id: u64,
    out: *mut IoItemState,
) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return false;
    };
    *out = IoItemState::default();
    let Some(app) = (unsafe { app.as_ref() }) else {
        return false;
    };
    let Some(item) = app.state.world().item(id) else {
        return false;
    };
    *out = IoItemState {
        id: item.id,
        anchor: item.transform.anchor,
        size: item.transform.size,
        health: item.durability.as_ref().map_or(0, |d| d.current()),
        simulated_ticks: item.simulated_ticks,
    };
    true
}
