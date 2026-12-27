# =============================================================================
# MusicFree Rust 后端生产级多阶段 Dockerfile
# 亮点：
#   1. 基于 rust:1-bookworm 自动剔除桌面端 Tauri 成员，只编译纯服务端三件套；
#   2. Strip 调试符号后二进制仅 ~15MB，最终运行镜像仅 ~90MB（含 CA 证书与健康检查）；
#   3. 严格非 root 用户运行（uid 10001），内置 Docker HEALTHCHECK 探活。
# =============================================================================

# ---------------- 阶段 1：编译 Rust 服务端 Release 二进制 ----------------
FROM rust:1-bookworm AS builder
WORKDIR /app

# 仅复制工作区清单与服务端相关 crate，最大化利用 Docker 层缓存
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps/server ./apps/server

# 容器内仅编译服务端，从工作区成员列表移除桌面端 Tauri 目录，避免拉取桌面 GUI 依赖
RUN sed -i '/"apps\/desktop\/src-tauri",/d' Cargo.toml \
    && cargo build --release -p musicfree-server \
    && strip /app/target/release/musicfree-server

# ---------------- 阶段 2：极简安全运行时镜像 ----------------
FROM debian:bookworm-slim AS runtime
WORKDIR /app

# 安装 HTTPS 根证书（访问上游音乐接口与大模型 API 必需）与 curl（用于容器健康探活）
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 musicfree \
    && useradd --uid 10001 --gid 10001 --shell /usr/sbin/nologin --create-home musicfree \
    && mkdir -p /app/releases \
    && chown -R musicfree:musicfree /app/releases

COPY --from=builder /app/target/release/musicfree-server /usr/local/bin/musicfree-server

# 切换到最小权限非 root 用户运行服务
USER musicfree

EXPOSE 3080

ENV SERVER_HOST=0.0.0.0
ENV SERVER_PORT=3080
ENV RUST_LOG=musicfree_server=info,musicfree_core=info,tower_http=info

HEALTHCHECK --interval=20s --timeout=4s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:3080/api/v1/health >/dev/null || exit 1

CMD ["musicfree-server"]
