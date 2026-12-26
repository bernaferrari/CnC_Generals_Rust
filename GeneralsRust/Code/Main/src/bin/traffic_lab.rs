//! See `generals_main::traffic_lab` and `generals_main::drive_lab`.
fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_default();
    let more = args.next();
    let played = if name == "drive" { generals_main::drive_lab::run(more.as_deref()) } else { generals_main::traffic_lab::run(&name, more.as_deref()) };
    match played {
        Ok(report) => println!("{report}"),
        Err(error) => { eprintln!("{error}"); std::process::exit(1); }
    }
}
