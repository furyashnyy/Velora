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
    case "$VELORA_BUILD_JOBS" in ""|*[!0-9]*|0) echo "Invalid VELORA_BUILD_JOBS" >&2; exit 1;; esac; \
    case "$VELORA_BUILD_LTO" in false|thin|fat) ;; *) echo "Invalid VELORA_BUILD_LTO" >&2; exit 1;; esac; \
    export CARGO_PROFILE_RELEASE_LTO="$VELORA_BUILD_LTO"; \
    if [ -f Cargo.lock ]; then cargo build --locked --release -j "$VELORA_BUILD_JOBS" -p velora-server; else cargo build --release -j "$VELORA_BUILD_JOBS" -p velora-server; fi; \
    install -D -m 0755 /src/target/release/velora-server /out/velora-server
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 --no-create-home velora && install -d -m 0700 -o 10001 -g 10001 /var/lib/velora && install -m 0600 -o 10001 -g 10001 /dev/null /var/lib/velora/.volume
COPY --from=build /out/velora-server /usr/local/bin/velora-server
COPY --chmod=0755 infrastructure/docker/entrypoint.sh /usr/local/bin/velora-entrypoint
USER 10001
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/velora-entrypoint"]
