use generals_main::shell_smoke::{format_shell_smoke_report, run_retail_presentation_smoke};

fn main() -> generals_sim::GameLogicResult<()> {
    let _ = env_logger::try_init();
    let r = run_retail_presentation_smoke(10)?;
    println!("{}", format_shell_smoke_report(&r));
    if !r.session_ok {
        std::process::exit(1);
    }
    Ok(())
}
