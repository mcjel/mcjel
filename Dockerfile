FROM rust:1.88-slim AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY templates/ templates/
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=builder --chown=65534:65534 /app/target/release/mcjel .
COPY --chown=65534:65534 static/ static/
ENV BIND_ADDR=0.0.0.0:8080
EXPOSE 8080
# nobody:nogroup
USER 65534:65534
CMD ["./mcjel"]
