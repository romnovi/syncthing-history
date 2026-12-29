# The UI is the same for every platform, so it is always built natively.
FROM --platform=$BUILDPLATFORM docker.io/library/node:26-alpine AS ui
WORKDIR /ui
RUN npm install --global pnpm@11.24.0
COPY ui/package.json ui/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY ui/ ./
RUN pnpm build

# Alpine's Rust targets musl, which gives a fully static binary.
# Same version as in backend/rust-toolchain.toml.
FROM docker.io/library/rust:1.101.0-alpine AS backend
ARG TARGETARCH
WORKDIR /src
COPY backend/ ./
COPY --from=ui /ui/dist /ui
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=target-$TARGETARCH,target=/src/target \
    UI_DIST=/ui cargo build --release --locked && cp target/release/syncthing-history / && \
    ./licenses.sh > /third-party.txt && cat /ui/licenses.md >> /third-party.txt

FROM scratch
LABEL org.opencontainers.image.title="syncthing-history" \
      org.opencontainers.image.description="Read-only web viewer for Syncthing's .stversions" \
      org.opencontainers.image.licenses="MIT"
COPY LICENSE /licenses/LICENSE
COPY --from=backend /third-party.txt /licenses/THIRD-PARTY.txt
COPY --from=backend /syncthing-history /syncthing-history
USER 1000:1000
EXPOSE 8080
ENTRYPOINT ["/syncthing-history"]
