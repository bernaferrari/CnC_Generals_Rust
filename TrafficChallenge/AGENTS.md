# Working on a traffic solver

Read README.md for the experiment, rules and commands. Work independently inside your assigned copy. The judge imports only src/solver.rs and the optional src/solver/ directory. Keep your implementation and its tests there. You may replace the entire starter algorithm.

Use the supplied Solver::plan interface and the dependencies already in Cargo.toml. Keep state on the solver instance. Derive decisions from the snapshot, tick and prior observations. Keep the same behavior on repeated runs. Do not read files, clocks, environment variables or other submissions, spawn background work, hardcode course solutions or change the referee. Use stderr for temporary diagnostics and remove them before submission.

Run the baseline first. Use a replay to locate the first failure, then check multiple seeds and both large cases. Verify with cargo fmt --check, cargo clippy --release --all-targets --locked -- -D warnings and cargo test --release --locked. Include a regression test for the behavior you improve. Keep generated results in runs/ or a *.replay.html file.

Leave your changes in this checkout. Report before and after arrivals, overlaps, turning, jam time, planner and full tick p95. Explain the runtime and memory costs, assumptions and any remaining failures. Do not publish the repository.
