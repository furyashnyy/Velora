# syntax=docker/dockerfile:1
ARG RUST_IMAGE=rust:bookworm
FROM ${RUST_IMAGE} AS build
WORKDIR /src
ARG TARGETARCH
ARG VELORA_BUILD_JOBS=2
ARG VELORA_BUILD_LTO=false
COPY . .
# Cache compiled dependencies across source changes; copy the binary OUT of the mount.
RUN --mount=type=cache,id=velora-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=velora-cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=velora-target-${TARGETARCH},target=/src/target,sharing=locked \
    set -eu; \
    jobs="${VELORA_BUILD_JOBS:-2}"; \
    lto="${VELORA_BUILD_LTO:-false}"; \
    case "$jobs" in ""|*[!0-9]*|0) echo "Invalid build jobs; using 2" >&2; jobs=2;; esac; \
    case "$lto" in false|thin|fat) ;; *) echo "Invalid build LTO; using false" >&2; lto=false;; esac; \
    echo "Velora build: jobs=$jobs lto=$lto"; \
    export CARGO_PROFILE_RELEASE_LTO="$lto"; \
    if [ -f Cargo.lock ]; then cargo build --locked --release -j "$jobs" -p velora-server; else cargo build --release -j "$jobs" -p velora-server; fi; \
    install -D -m 0755 /src/target/release/velora-server /out/velora-server
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 --no-create-home velora && install -d -m 0700 -o 10001 -g 10001 /var/lib/velora && install -m 0600 -o 10001 -g 10001 /dev/null /var/lib/velora/.volume
COPY --from=build /out/velora-server /usr/local/bin/velora-server
COPY --chmod=0755 infrastructure/docker/entrypoint.sh /usr/local/bin/velora-entrypoint
USER 10001
ENV APP_BIND=0.0.0.0:8080
EXPOSE 8080
HEALTHCHECK --start-period=60s --interval=20s --timeout=5s --retries=5 CMD ["/usr/local/bin/velora-server", "--healthcheck"]
ENTRYPOINT ["/usr/local/bin/velora-entrypoint"]
