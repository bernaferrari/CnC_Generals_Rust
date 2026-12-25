//! See `generals_main::traffic_lab`.
fn main() {
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_default();
    match generals_main::traffic_lab::run(&name, args.next().as_deref()) {
        Ok(report) => println!("{report}"),
        Err(error) => { eprintln!("{error}"); std::process::exit(1); }
    }
}
