FROM rust:1.99-bookworm AS builder
WORKDIR /build
COPY Cargo.lock Cargo.toml ./
COPY src/ src/
RUN cargo build --locked --release --features judge --bin traffic-challenge

FROM python:3.13-slim-bookworm
WORKDIR /opt/traffic
COPY --from=builder /build/target/release/traffic-challenge ./judge
COPY scripts/ ./scripts/
COPY isolation/entrypoint.sh ./
USER 65532:65532
RUN ./judge --list quick && python3 -B scripts/bench.py judge --help
ENTRYPOINT ["/bin/sh", "/opt/traffic/entrypoint.sh"]
