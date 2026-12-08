# syntax=docker/dockerfile:1
# Multi-arch image (linux/amd64, linux/arm64). Rust is cross-compiled on the build
# platform via tonistiigi/xx instead of running the compiler under QEMU.

FROM --platform=$BUILDPLATFORM node:24-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM --platform=$BUILDPLATFORM tonistiigi/xx:1.6.1 AS xx

FROM --platform=$BUILDPLATFORM rust:1-bookworm AS build
COPY --from=xx / /
ARG TARGETPLATFORM
RUN apt-get update && apt-get install -y --no-install-recommends clang lld && rm -rf /var/lib/apt/lists/*
RUN xx-apt-get install -y --no-install-recommends gcc libc6-dev
RUN rustup target add "$(xx-cargo --print-target-triple)"
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY src/ src/
COPY migrations/ migrations/
COPY --from=web /src/web/dist web/dist
ARG KRAMURI_GIT_COMMIT=unknown
ENV KRAMURI_GIT_COMMIT=$KRAMURI_GIT_COMMIT
RUN xx-cargo build --release --locked \
    && xx-verify target/$(xx-cargo --print-target-triple)/release/kramuri \
    && cp target/$(xx-cargo --print-target-triple)/release/kramuri /kramuri

FROM debian:bookworm-slim
# Fonts are needed to render <text> elements in SVG previews.
RUN apt-get update \
    && apt-get install -y --no-install-recommends fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 1000 --home-dir /data kramuri \
    && mkdir -p /data && chown kramuri /data
COPY --from=build /kramuri /usr/local/bin/kramuri
USER kramuri
ENV KRAMURI_DATA_DIR=/data \
    KRAMURI_CONTAINER=1 \
    KRAMURI_BIND=0.0.0.0:8080
VOLUME ["/data"]
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/kramuri"]
