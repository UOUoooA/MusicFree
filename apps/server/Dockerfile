# 阶段 1：多阶段编译 Rust 后端（仅构建独立后端二进制）
FROM rust:1.83-slim-bookworm AS builder
WORKDIR /app

RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml ./
COPY crates ./crates
COPY apps/server ./apps/server

RUN cargo build --release --manifest-path apps/server/Cargo.toml

# 阶段 2：极简运行镜像（< 25 MB）
FROM debian:bookworm-slim
WORKDIR /app
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/apps/server/target/release/musicfree-server /usr/local/bin/musicfree-server

EXPOSE 3080
ENV SERVER_HOST=0.0.0.0
ENV SERVER_PORT=3080

CMD ["musicfree-server"]
