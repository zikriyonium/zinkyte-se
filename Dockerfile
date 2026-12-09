FROM rust:1.83-slim AS builder
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=builder /app/target/release/zinkyte-api /app/zinkyte-api
COPY --from=builder /app/crates/zinkyte-api/static /app/crates/zinkyte-api/static
EXPOSE 8080
CMD ["/app/zinkyte-api"]
