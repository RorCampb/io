#![cfg(feature = "snapshot-profiling")]

use io_profiler::{Context, Phase, Role, TrackingAllocator};
use io_types::Vec3;
use io_world::{Item, Space, World, WorldView};

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

#[test]
fn profiled_snapshot_remains_isolated_and_records_clone_and_release() {
    let mut world = World::new(
        Space::new(Vec3::new(1000., 1000., 1000.)),
        vec![Item {
            id: 1,
            ..Item::default()
        }],
    );
    io_profiler::set_role(Role::Reader);
    io_profiler::start();
    let snapshot = io_profiler::with_tick(7, || {
        io_profiler::with_context(Context::Publication, || world.snapshot())
    });
    assert!(world.set_pose(1, Vec3::new(100., 100., 0.), 0.));
    assert_eq!(snapshot.item(1).unwrap().transform.anchor, Vec3::default());
    assert!(snapshot.query(Vec3::new(100., 100., 0.), 1.).is_empty());
    drop(snapshot);
    let events = io_profiler::stop_and_take();

    for phase in [
        Phase::CloneItems,
        Phase::CloneVisualIndex,
        Phase::ClonePhysicalIndex,
        Phase::DropItems,
        Phase::DropVisualIndex,
    ] {
        let event = events
            .iter()
            .find(|event| std::mem::discriminant(&event.phase) == std::mem::discriminant(&phase))
            .unwrap();
        assert!(matches!(event.role, Role::Reader));
        assert!(matches!(event.context, Context::Publication));
        assert_eq!(event.tick, 7);
        assert!(event.cpu_ns.is_some());
        if matches!(
            phase,
            Phase::CloneItems | Phase::CloneVisualIndex | Phase::ClonePhysicalIndex
        ) {
            assert_eq!(event.allocation_calls, 0);
        }
    }
}
