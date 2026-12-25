//! See `generals_main::match_lab`.
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let number = |i: usize, or| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    match generals_main::match_lab::run(number(0, 15), number(1, 1), args.get(2).map(String::as_str)) {
        Ok(report) => println!("{report}"),
        Err(error) => { eprintln!("{error}"); std::process::exit(1); }
    }
}
