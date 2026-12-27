#!/usr/bin/env bash
# =============================================================================
# MusicFree 阿里云 Ubuntu 24.04 一键初始化与部署准备脚本
# 适用机型：2核 2G 轻量应用服务器 / ECS（中国大陆地域）
# 脚本功能（全程幂等，重复运行安全无副作用）：
#   1. 自动配置 2GB Swap 交换分区，给 2G 内存主机加装防 OOM 安全气囊；
#   2. 通过阿里云官方国内镜像源高速安装 Docker Engine 与 Docker Compose 插件；
#   3. 配置国内可用 Docker Hub 镜像加速器与容器日志轮转，防止拉镜超时或日志撑爆磁盘；
#   4. 自动在 deploy/.env 中生成 32 位以上加密随机强密码（PG / Redis / JWT），权限锁死为 600。
# =============================================================================

set -euo pipefail

APP_DIR="${APP_DIR:-/opt/musicfree}"
ENV_FILE="${APP_DIR}/deploy/.env"

if [[ "${EUID}" -ne 0 ]]; then
  echo "❌ 请使用 root 账号执行本脚本（或加 sudo bash deploy/setup-ubuntu.sh）"
  exit 1
fi

echo "==> [1/4] 检查并配置 2GB Swap 安全交换分区（保护 2G 内存不 OOM）"
if ! swapon --show | grep -q "/swapfile"; then
  if [[ ! -f /swapfile ]]; then
    fallocate -l 2G /swapfile
    chmod 600 /swapfile
    mkswap /swapfile
  fi
  swapon /swapfile
  if ! grep -q "^/swapfile " /etc/fstab; then
    echo "/swapfile none swap sw 0 0" >> /etc/fstab
  fi
  sysctl -w vm.swappiness=20 >/dev/null
  echo "vm.swappiness=20" > /etc/sysctl.d/99-musicfree-swap.conf
  echo "✅ 已启用 2GB Swap"
else
  echo "✅ Swap 已就绪，跳过"
fi

echo "==> [2/4] 通过阿里云国内镜像源安装 Docker 与 Compose 插件"
if ! command -v docker >/dev/null 2>&1; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -y
  apt-get install -y ca-certificates curl gnupg openssl
  install -m 0755 -d /etc/apt/keyrings
  curl -fsSL https://mirrors.aliyun.com/docker-ce/linux/ubuntu/gpg | gpg --dearmor -o /etc/apt/keyrings/docker.gpg
  chmod a+r /etc/apt/keyrings/docker.gpg
  echo \
    "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.gpg] https://mirrors.aliyun.com/docker-ce/linux/ubuntu \
    $(. /etc/os-release && echo "${VERSION_CODENAME}") stable" \
    > /etc/apt/sources.list.d/docker.list
  apt-get update -y
  apt-get install -y docker-ce docker-ce-cli containerd.io docker-compose-plugin
  systemctl enable --now docker
  echo "✅ Docker 安装完成"
else
  echo "✅ 检测到已安装 Docker：$(docker --version)"
fi

echo "==> [3/4] 配置国内镜像加速与容器日志轮转策略"
mkdir -p /etc/docker
cat > /etc/docker/daemon.json <<'EOF'
{
  "registry-mirrors": [
    "https://docker.1ms.run",
    "https://docker.xuanyuan.me",
    "https://docker.m.daocloud.io"
  ],
  "log-driver": "json-file",
  "log-opts": {
    "max-size": "10m",
    "max-file": "3"
  }
}
EOF
systemctl daemon-reload
systemctl restart docker
echo "✅ Docker 国内加速配置完成"

echo "==> [4/4] 生成生产环境强密码配置文件 (${ENV_FILE})"
mkdir -p "${APP_DIR}/deploy"
if [[ ! -f "${ENV_FILE}" ]]; then
  PG_PASS="$(openssl rand -hex 16)"
  REDIS_PASS="$(openssl rand -hex 16)"
  JWT_SEC="$(openssl rand -hex 32)"

  cat > "${ENV_FILE}" <<EOF
# 由 setup-ubuntu.sh 自动生成的生产环境密钥配置（请妥善保管，切勿上传到 Git）
MUSICFREE_IMAGE=ghcr.nju.edu.cn/uouoooa/musicfree-server:latest
SERVER_BIND_PORT=3080

POSTGRES_USER=musicfree
POSTGRES_PASSWORD=${PG_PASS}
POSTGRES_DB=musicfree

REDIS_PASSWORD=${REDIS_PASS}
JWT_SECRET=${JWT_SEC}

JWT_ACCESS_TTL_SECS=1800
JWT_REFRESH_TTL_DAYS=14
SEARCH_CACHE_TTL_SECS=300
RATE_LIMIT_SEARCH_PER_MIN=45
RATE_LIMIT_AUTH_PER_MIN=15
RATE_LIMIT_AI_PER_DAY=60

LLM_BASE_URL=
LLM_API_KEY=
LLM_MODEL=
EOF
  chmod 600 "${ENV_FILE}"
  echo "✅ 已自动生成高强度随机密钥并写入 ${ENV_FILE}（权限 600）"
else
  echo "✅ 检测到已有 ${ENV_FILE}，保留原配置不覆盖"
fi

echo ""
echo "====================================================================="
echo "🎉 服务器基础环境全部就绪！下一步执行以下命令即可启动全套服务："
echo "   cd ${APP_DIR}"
echo "   docker compose -f deploy/docker-compose.yml --env-file deploy/.env up -d"
echo "   curl http://127.0.0.1:3080/api/v1/health"
echo "====================================================================="
