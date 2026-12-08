//! Dedicated process: normal `io` binaries never install this allocator.
use std::{env, path::Path, process::ExitCode};

#[global_allocator]
static ALLOCATOR: io_profiler::TrackingAllocator = io_profiler::TrackingAllocator;

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let (path, frames, warmup) = match args.as_slice() {
        [path, frames, warmup] => match (frames.parse::<usize>(),warmup.parse::<usize>()) {
            (Ok(frames),Ok(warmup)) if frames>0 => (path,frames,warmup),
            _ => { eprintln!("frames must be positive integers and warmup nonnegative"); return ExitCode::from(2); }
        },
        _ => { eprintln!("Usage: io-snapshot-profile SCENE MEASURED_FRAMES WARMUP_FRAMES"); return ExitCode::from(2); }
    };
    match io::probe_worker_profiled(Path::new(path), frames, warmup) {
        Ok(report) => {
            let Some(profile)=report.snapshot_profile.as_ref() else {eprintln!("Missing profile");return ExitCode::FAILURE;};
            if profile.events.is_empty() {
                eprintln!("Profile is empty");return ExitCode::FAILURE;
            }
            if let Some(event) = profile.events.iter().find(|event| event.cpu_ns.is_none()) {
                eprintln!("Thread CPU clock unavailable for {:?} on {:?} at tick {}", event.phase, event.role, event.tick);
                return ExitCode::FAILURE;
            }
            println!("{}",serde_json::to_string(&report).unwrap());
            ExitCode::SUCCESS
        }
        Err(error) => {eprintln!("Snapshot profile failed: {error}");ExitCode::FAILURE}
    }
}
