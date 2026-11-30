# --- build -----------------------------------------------------------------------------
FROM rust:1.94-bookworm AS build
WORKDIR /src

# Dependencies first, in their own layer: a change in src/ does not rebuild them.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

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
    && mkdir /data && chown pregonero /data

COPY --from=build /src/target/release/pregonero /usr/local/bin/pregonero

USER pregonero
WORKDIR /data
ENV PREGONERO_DB=/data/pregonero.db
VOLUME /data
ENTRYPOINT ["pregonero"]
