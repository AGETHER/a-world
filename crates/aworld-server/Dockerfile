FROM docker.io/library/rust:1.100.1-bookworm AS build
ARG CARGO_BUILD_JOBS=4
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates/ crates/
RUN cargo build --locked --release -p aworld-server

FROM docker.io/library/debian:bookworm-slim
COPY --from=build /src/target/release/aworld-server /usr/local/bin/aworld-server
ENV AWORLD_SERVER_BIND_ADDR=0.0.0.0:8080
EXPOSE 8080
USER 65534:65534
STOPSIGNAL SIGINT
ENTRYPOINT ["/usr/local/bin/aworld-server"]
