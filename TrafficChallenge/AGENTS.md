# Traffic Challenge contestant instructions

Work independently within your assigned copy. Read README.md and PROTOCOL.md. The submission is your compiled Wasm solver. Change src/solver.rs and its submodules only. Keep Solver::plan and the supplied dependencies. You may replace the entire starter algorithm and its implementation-specific tests. Keep equivalent behavioral checks and add a regression for the failure you address.

Use the tick, snapshot and solver-owned memory. Inputs may be permuted and orders can change. Derive decisions from observed geometry and traffic. Do not recognize authored cases, bake in command sequences, inspect other submissions or change the judge. Keep runs deterministic. Do not use files, environment variables, clocks, threads or network access.

Measure a baseline before editing. Inspect a replay to locate the first failure. Test other seeds and actor orders, the two large crossings and the weakest formation. Keep generated files under runs/. Verify formatting and release tests. Build a distinctively named module with python3 scripts/bench.py build runs/your-name.wasm and check it with python3 scripts/bench.py judge runs/your-name.wasm.

Leave the module and source in your checkout. Report before and after scores, arrivals, worst group, overlaps, jam time, turning and p95 cost. Explain your algorithm, complexity, assumptions and unresolved regressions. Do not publish or push the checkout.
