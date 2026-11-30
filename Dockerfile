ARG RUST_IMAGE=rust:bookworm
FROM ${RUST_IMAGE} AS build
WORKDIR /src
COPY . .
RUN if [ -f Cargo.lock ]; then cargo build --locked --release -j 1 -p velora-server; else cargo build --release -j 1 -p velora-server; fi
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 --no-create-home velora && install -d -m 0700 -o 10001 -g 10001 /var/lib/velora && install -m 0600 -o 10001 -g 10001 /dev/null /var/lib/velora/.volume
COPY --from=build /src/target/release/velora-server /usr/local/bin/velora-server
COPY --chmod=0755 infrastructure/docker/entrypoint.sh /usr/local/bin/velora-entrypoint
USER 10001
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/velora-entrypoint"]
