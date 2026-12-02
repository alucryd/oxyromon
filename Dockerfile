# Two stages: the sources and toolchains stay in the builder, and only the
# binary reaches the published image.
FROM alpine AS builder

# NOTE: Trunk's musl build runs natively here, and the wasm-bindgen/wasm-opt
# tools it downloads run without gcompat. GNU `tar` is needed by the web UI's
# fetch-webawesome.sh hook, which extracts one directory by name, something
# BusyBox tar cannot do.
RUN apk add --no-cache build-base curl musl-dev rustup tar && \
    rustup-init -y --profile minimal --target wasm32-unknown-unknown && \
    curl -fsSL https://github.com/trunk-rs/trunk/releases/download/v0.21.14/trunk-x86_64-unknown-linux-musl.tar.gz | tar -xzf- -C /usr/local/bin

WORKDIR /usr/src/oxyromon
COPY . .
RUN . /root/.cargo/env && \
    cargo install \
    --features server \
    --root /usr/local \
    --path .

FROM alpine

COPY --from=builder /usr/local/bin/oxyromon /usr/bin/oxyromon

ENV OXYROMON_DATA_DIRECTORY=/data \
    OXYROMON_ROM_DIRECTORY=/roms

VOLUME [ "/data", "/roms" ]

ENTRYPOINT ["oxyromon"]
CMD ["--help"]
