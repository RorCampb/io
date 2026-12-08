//! Opt-in per-thread snapshot timing and Rust allocation instrumentation.
//! Install `TrackingAllocator` only in the dedicated profiling binary.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::{atomic::{AtomicBool, Ordering}, Mutex, OnceLock},
    time::Instant,
};

static ENABLED: AtomicBool = AtomicBool::new(false);
static EVENTS: OnceLock<Mutex<Vec<Event>>> = OnceLock::new();

#[derive(Clone, Copy, Default)]
struct Counts { allocs: u64, allocated: u64, frees: u64, freed: u64, reallocs: u64, reallocated: u64 }
thread_local! {
    static COUNTS: Cell<Counts> = const { Cell::new(Counts {allocs:0,allocated:0,frees:0,freed:0,reallocs:0,reallocated:0}) };
    static ROLE: Cell<Role> = const { Cell::new(Role::Other) };
    static CONTEXT: Cell<Context> = const { Cell::new(Context::Other) };
    static TICK: Cell<u64> = const { Cell::new(0) };
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all="snake_case")]
pub enum Role { Reader, Worker, Other }
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all="snake_case")]
pub enum Context { Publication, Tick, Reader, Other }
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all="snake_case")]
pub enum Phase {
    ClonePoses, CloneOther, CloneItems, CloneVisualIndex, ClonePhysicalIndex, CloneGame,
    DropPoses, DropItems, DropVisualIndex, DropPhysicalIndex, DropGame,
    SelectActive, Simulate, WorldState, PluginUpdate, Animation, PollSnapshot, PrepareFrame,
    CollectUpdate, ApplyUpdate,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct Event {
    pub phase: Phase,
    pub context: Context,
    pub role: Role,
    pub tick: u64,
    pub wall_ns: u64,
    pub cpu_ns: Option<u64>,
    pub allocation_calls: u64,
    pub allocated_bytes: u64,
    pub deallocation_calls: u64,
    pub deallocated_bytes: u64,
    pub reallocation_calls: u64,
    pub reallocated_bytes: u64,
}

/// Only the process built with this global allocator reports Rust allocation events.
pub struct TrackingAllocator;
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() && enabled() { let _=COUNTS.try_with(|c| {let mut x=c.get();x.allocs+=1;x.allocated+=layout.size() as u64;c.set(x)}); }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() && enabled() { let _=COUNTS.try_with(|c| {let mut x=c.get();x.allocs+=1;x.allocated+=layout.size() as u64;c.set(x)}); }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if enabled() { let _=COUNTS.try_with(|c| {let mut x=c.get();x.frees+=1;x.freed+=layout.size() as u64;c.set(x)}); }
        unsafe { System.dealloc(ptr,layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr,layout,size) };
        if !new.is_null() && enabled() { let _=COUNTS.try_with(|c| {let mut x=c.get();x.reallocs+=1;x.reallocated+=size as u64;c.set(x)}); }
        new
    }
}

pub fn enabled() -> bool { ENABLED.load(Ordering::Relaxed) }
pub fn set_role(role: Role) { ROLE.with(|x| x.set(role)); }
pub fn context() -> Context { CONTEXT.with(Cell::get) }
pub fn tick() -> u64 { TICK.with(Cell::get) }
pub fn set_tick(tick: u64) { TICK.with(|x|x.set(tick)); }
pub fn with_tick<T>(tick: u64, action: impl FnOnce() -> T) -> T {
    struct Restore(u64);
    impl Drop for Restore { fn drop(&mut self) { TICK.with(|x| x.set(self.0)); } }
    let old=TICK.with(|x| x.replace(tick));
    let _guard=Restore(old);
    action()
}
pub fn with_context<T>(context: Context, action: impl FnOnce() -> T) -> T {
    struct Restore(Context);
    impl Drop for Restore { fn drop(&mut self) { CONTEXT.with(|x| x.set(self.0)); } }
    let old=CONTEXT.with(|x| x.replace(context));
    let _guard=Restore(old);
    action()
}
pub fn start() {
    let mut events=EVENTS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
    events.clear();
    ENABLED.store(true,Ordering::SeqCst);
}
pub fn stop_and_take() -> Vec<Event> {
    ENABLED.store(false,Ordering::SeqCst);
    std::mem::take(&mut *EVENTS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap())
}

#[cfg(any(target_os="macos", target_os="linux"))]
fn thread_cpu_ns() -> Option<u64> {
    use std::os::raw::{c_int,c_long};
    #[repr(C)] struct Timespec { seconds: c_long, nanoseconds: c_long }
    unsafe extern "C" { fn clock_gettime(clock_id: c_int, value: *mut Timespec) -> c_int; }
    #[cfg(target_os="macos")] const THREAD_CLOCK:c_int=16;
    #[cfg(target_os="linux")] const THREAD_CLOCK:c_int=3;
    let mut value=Timespec{seconds:0,nanoseconds:0};
    if unsafe { clock_gettime(THREAD_CLOCK,&mut value) } != 0 || value.seconds<0 || value.nanoseconds<0 { return None; }
    (value.seconds as u64).checked_mul(1_000_000_000)?.checked_add(value.nanoseconds as u64)
}
#[cfg(not(any(target_os="macos", target_os="linux")))]
fn thread_cpu_ns() -> Option<u64> { None }

pub fn measure<T>(phase: Phase, action: impl FnOnce() -> T) -> T {
    if !enabled() { return action(); }
    let before=COUNTS.with(Cell::get);
    let wall=Instant::now();
    let cpu=thread_cpu_ns();
    let result=action();
    let cpu_end=thread_cpu_ns();
    let wall_ns=wall.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    let after=COUNTS.with(Cell::get);
    let event=Event {
        phase,context:context(),role:ROLE.with(Cell::get),tick:tick(),wall_ns,
        cpu_ns:cpu.zip(cpu_end).and_then(|(a,b)|b.checked_sub(a)),
        allocation_calls:after.allocs-before.allocs,allocated_bytes:after.allocated-before.allocated,
        deallocation_calls:after.frees-before.frees,deallocated_bytes:after.freed-before.freed,
        reallocation_calls:after.reallocs-before.reallocs,reallocated_bytes:after.reallocated-before.reallocated,
    };
    EVENTS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap().push(event);
    result
}
