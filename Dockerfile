ARG RUST_IMAGE=rust:bookworm
FROM ${RUST_IMAGE} AS build
WORKDIR /src
COPY . .
RUN if [ -f Cargo.lock ]; then cargo build --locked --release -p velora-server; else cargo build --release -p velora-server; fi
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 --no-create-home velora
COPY --from=build /src/target/release/velora-server /usr/local/bin/velora-server
USER 10001
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/velora-server"]
