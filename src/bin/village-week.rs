use std::{env, path::PathBuf};
fn main() -> Result<(), String> {
    use io::village_run::Mode;
    let mut args = env::args().skip(1).peekable();
    let mode = match args.peek().map(String::as_str) {
        Some("--unloaded") => {
            args.next();
            Mode::Unloaded
        }
        Some("--loaded") => {
            args.next();
            Mode::Loaded
        }
        _ => Mode::Loaded,
    };
    let days = args
        .next()
        .unwrap_or_else(|| "7".into())
        .parse()
        .map_err(|_| "expected day count")?;
    let scene = args.next().map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/village-life.json")
    });
    if args.next().is_some() {
        return Err("usage: village-week [--loaded|--unloaded] [days] [scene]".into());
    }
    let report = io::village_run::simulate_mode(&scene, days, mode)?;
    serde_json::to_writer(std::io::stdout(), &report).map_err(|e| e.to_string())
}
