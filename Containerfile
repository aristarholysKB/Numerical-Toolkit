FROM docker.io/library/rust:1.94.0-bookworm@sha256:365468470075493dc4583f47387001854321c5a8583ea9604b297e67f01c5a4f AS builder
ENV RUSTUP_TOOLCHAIN=1.94.0 CARGO_BUILD_JOBS=4
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
COPY crates crates
COPY sdk sdk
RUN --mount=type=secret,id=cargo_ca \
    if [ -f /run/secrets/cargo_ca ]; then export CARGO_HTTP_CAINFO=/run/secrets/cargo_ca; fi && \
    cargo build --release --locked -p ntk-cli -p ntk-sdk

FROM docker.io/library/debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS core
LABEL org.opencontainers.image.title="Numerical Toolkit Core" \
      org.opencontainers.image.version="1.9.0" \
      org.opencontainers.image.licenses="MIT" \
      org.opencontainers.image.source="https://github.com/AristarhK/Numerical-Toolkit"
COPY --from=builder /src/target/release/ntk-cli /usr/local/bin/ntk-cli
COPY --from=builder /src/target/release/libntk_sdk.so /usr/local/lib/libntk_sdk.so
COPY LICENSE docs/THIRD_PARTY.txt /usr/share/doc/ntk/
COPY sdk /usr/share/ntk/sdk
COPY examples /usr/share/ntk/examples
RUN chmod -R a+rX /usr/share/ntk /usr/share/doc/ntk && mkdir /work && chown 65532:65532 /work
WORKDIR /work
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/ntk-cli"]
CMD ["--help"]
