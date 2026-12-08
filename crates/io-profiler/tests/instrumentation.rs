use io_profiler::{Context, Phase, Role, TrackingAllocator};

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

#[test]
fn records_thread_cpu_and_allocation_events_in_the_requested_scope() {
    io_profiler::set_role(Role::Reader);
    io_profiler::start();
    io_profiler::with_tick(42, || io_profiler::with_context(Context::Publication, || {
        io_profiler::measure(Phase::CloneItems, || {
            let mut bytes=Vec::with_capacity(8192);
            bytes.resize(8192,7u8);
            std::hint::black_box(&bytes);
            drop(bytes);
        });
    }));
    let events=io_profiler::stop_and_take();
    assert_eq!(events.len(),1);
    let event=&events[0];
    assert!(matches!(event.role,Role::Reader));
    assert!(matches!(event.context,Context::Publication));
    assert!(matches!(event.phase,Phase::CloneItems));
    assert_eq!(event.tick,42);
    assert!(event.cpu_ns.is_some());
    assert!(event.allocation_calls>=1 && event.allocated_bytes>=8192);
    assert!(event.deallocation_calls>=1 && event.deallocated_bytes>=8192);
}
