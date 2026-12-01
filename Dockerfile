# --- build -----------------------------------------------------------------------------
FROM rust:1.94-bookworm AS build
WORKDIR /src

# Dependencies first, in their own layer: a change in src/ does not rebuild them.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

# litestream replicates the database to object storage (deploy/replicated.sh). Pinned by
# version and checksum per architecture, since it comes from outside the repository.
ARG TARGETARCH
ARG LITESTREAM_VERSION=0.5.16
RUN set -eu; \
    case "${TARGETARCH:-amd64}" in \
      amd64) arch=x86_64; sha=9e29112380a942e4a62ee07773684396cb8b308dc4d67e130bef41f75e937f0a ;; \
      arm64) arch=arm64;  sha=678022e4103145302598e35d37f8718392d42e153feeb1e2d4a64dd0cd3aaf10 ;; \
      *) echo "no litestream build pinned for architecture: ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/litestream.tar.gz \
      "https://github.com/benbjohnson/litestream/releases/download/v${LITESTREAM_VERSION}/litestream-${LITESTREAM_VERSION}-linux-${arch}.tar.gz"; \
    echo "${sha}  /tmp/litestream.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/litestream.tar.gz -C /usr/local/bin litestream; \
    rm /tmp/litestream.tar.gz

COPY src ./src
# The start image is embedded with include_bytes!.
COPY logo/pregonero-start.jpg ./logo/
RUN touch src/main.rs && cargo build --release --locked

# --- run -------------------------------------------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data pregonero \
    && mkdir -p /data && chown pregonero /data

COPY --from=build /src/target/release/pregonero /usr/local/bin/pregonero
COPY --from=build /usr/local/bin/litestream /usr/local/bin/litestream
COPY deploy/litestream.yml /etc/litestream.yml
COPY deploy/replicated.sh /usr/local/bin/pregonero-replicated

USER pregonero
WORKDIR /data
ENV PREGONERO_DB=/data/pregonero.db
VOLUME /data
# Without LITESTREAM_BUCKET it just execs pregonero, so compose works as before.
ENTRYPOINT ["pregonero-replicated"]
