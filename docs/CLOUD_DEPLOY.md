# MusicFree 阿里云 Ubuntu 24.04 生产部署指南

本指南面向 **2核 2G 轻量应用服务器（中国大陆地域，Ubuntu 24.04）**，采用企业级全容器化方案：**Rust 后端 + PostgreSQL 16 + Redis 7**。

核心安全与工程特性：
- **零服务器本地编译**：Rust 后端由 GitHub Actions 在云端自动编译并发布到 GHCR，2G 服务器只需秒级拉取镜像；
- **零数据库公网暴露**：PostgreSQL (`5432`) 与 Redis (`6379`) 仅绑定服务器内部 `127.0.0.1`，公网完全扫描不到，本地 DBX 通过加密 SSH 隧道直连；
- **防 OOM 与防爆盘**：自动配置 2GB Swap、Redis 128MB 内存封顶、容器内存限额与日志滚动清理。

---

## 第一步：阿里云控制台准备（2 分钟）

1. **开机并设置 root 密码**
   - 在轻量应用服务器控制台，确认服务器状态为「运行中」；
   - 点击 **设置密码**，设置强密码并自己妥善保存。
2. **放行防火墙端口 `3080`**
   - 点进服务器详情页 -> 左侧 **防火墙** -> **添加规则**：
     - 应用类型：`自定义`
     - 协议：`TCP`
     - 端口：`3080`
     - 备注：`MusicFree API`
   - **切记不要放行 `5432` 和 `6379`！** 保持数据库和 Redis 仅本机可见最安全。

---

## 第二步：确保 GitHub 镜像已构建且公开（仅首次）

1. 打开你的 GitHub 仓库 `https://github.com/UOUoooA/MusicFree/actions`；
2. 等待 **Publish Server Docker Image** 变绿（首次构建约 3~5 分钟）；
3. 进入 GitHub 主页右侧 **Packages -> `musicfree-server` -> Package settings -> Change visibility -> Public**，确保服务器可以匿名直接拉取。

---

## 第三步：SSH 登录服务器并一键上线（3 分钟）

在 Windows 终端（PowerShell）输入：

```powershell
ssh root@你的公网IP
```

首次连接提示 `Are you sure you want to continue connecting` 输入 `yes` 回车，然后输入刚设的 root 密码（输入时屏幕不显示星号，输完直接回车）。

连上服务器后，依次复制粘贴运行下面 3 段命令：

### 1. 拉取项目部署配置

```bash
apt-get update && apt-get install -y git
git clone -b dev https://github.com/UOUoooA/MusicFree.git /opt/musicfree
cd /opt/musicfree
```
> 若服务器连 GitHub 偶尔较慢，可用国内加速镜像克隆：`git clone -b dev https://gh-proxy.com/https://github.com/UOUoooA/MusicFree.git /opt/musicfree`

### 2. 一键初始化 Docker、Swap 与随机强密码

```bash
bash /opt/musicfree/deploy/setup-ubuntu.sh
```

### 3. 拉取镜像并启动全套云端服务

```bash
cd /opt/musicfree
docker compose -f deploy/docker-compose.yml --env-file deploy/.env up -d
```

> 若 `ghcr.nju.edu.cn` 偶尔拉取超时，可把 `deploy/.env` 中的 `MUSICFREE_IMAGE` 改为 `ghcr.io/uouoooa/musicfree-server:latest` 再执行一次上面的 `up -d`。

### 4. 验收健康检查

```bash
curl -s http://127.0.0.1:3080/api/v1/health
```

看到返回中出现 `"db_driver":"postgres"` 且 `"cache_backend":"redis"`，说明 **Rust + PostgreSQL 16 + Redis 7 全套云端服务已正式上线！**

---

## 第四步：桌面端切到云端 & DBX 连云端 PostgreSQL

### 1. 桌面端切换云端地址
打开 MusicFree 桌面端 -> 右上角头像 -> **服务与节点设置** -> 填入：
`http://你的公网IP:3080` -> 点击 **保存并连接**，立刻就能和云端数据库实时同步！

### 2. 本地 DBX 通过 SSH 隧道安全查看云端数据库
在服务器上查看自动生成的数据库密码：
```bash
grep POSTGRES_PASSWORD /opt/musicfree/deploy/.env
```
在 DBX 新建 PostgreSQL 连接：
- **开启 SSH Tunnel（SSH 隧道）**：
  - SSH Host：`你的公网IP`
  - SSH Port：`22`
  - SSH User：`root`
  - SSH Password：你的服务器登录密码
- **PostgreSQL 常规配置**：
  - Host：`127.0.0.1`
  - Port：`5432`
  - Database：`musicfree`
  - User：`musicfree`
  - Password：上面查到的 `POSTGRES_PASSWORD`

---

## 第五步：开启全自动 CD 流水线（标准分支隔离：`dev` 开发、`main` 发版）

本项目采用标准双分支发布隔离机制：
- **`dev` 分支（开发环境）**：日常写代码、调界面、修 Bug 全部在 `dev` 提交，推送后**仅运行 `MusicFree CI` 门禁检查**，绝不干扰线上服务；
- **`main` 分支（生产分支）**：开发验收完毕后将 `dev` 合并到 `main`，即自动按改动范围触发生产发布：
  - 改动后端/核心库/编排文件 -> 自动触发 **Build & Deploy Server (CD)**（测试 -> 构建镜像 -> SSH 无中断热更新阿里云 -> 健康验收/失败回滚）；
  - 改动桌面端/版本号文件 -> 自动触发 **Build & Release Desktop (CD)**（门禁 -> Windows NSIS 打包 -> GitHub Releases 归档 -> 阿里云原子推送全员更新）。

只需在首次配一次专用的免密部署 SSH 密钥（约 1 分钟）：

### 1. 在阿里云服务器生成一对专用部署密钥
```bash
ssh-keygen -t ed25519 -C "github-actions-deploy" -f ~/.ssh/musicfree_deploy -N ""
cat ~/.ssh/musicfree_deploy.pub >> ~/.ssh/authorized_keys
chmod 600 ~/.ssh/authorized_keys
cat ~/.ssh/musicfree_deploy
```
把最后一条 `cat ~/.ssh/musicfree_deploy` 输出的完整私钥（从 `-----BEGIN OPENSSH PRIVATE KEY-----` 到 `-----END OPENSSH PRIVATE KEY-----`）复制下来。

### 2. 在 GitHub 仓库填入 3 个 Secrets
打开你的 GitHub 仓库 -> **Settings -> Secrets and variables -> Actions -> New repository secret**，依次添加：
- `ALIYUN_HOST`：`47.108.146.92`
- `ALIYUN_USER`：`root`
- `ALIYUN_SSH_KEY`：粘贴刚才复制的完整部署私钥

配置完成后，以后只需在 `dev` 安心开发，准备上线时把 `dev` 合并到 `main`（本地合并推送或在 GitHub 提 PR 点 Merge），前后端就会全自动完成测试、打包与阿里云上线！

---

## 第六步：Windows 桌面端全自动打包与全员推更（无需本地编译、无需手拖上传！）

项目已内置桌面端三阶段自动发布流水线（`.github/workflows/publish-desktop.yml`）：
`Windows 云端编译与 NSIS 打包` -> `自动归档 GitHub Releases` -> `复用上述阿里云免密密钥原子推送到线上并双验收`（**不需要新增任何 Secret**）。

支持 2 种发版方式（`dev` 日常开发推送不会触发打包）：
1. **合并 `dev` 到 `main` 自动发版（推荐）**：确认功能与图标无误并升好版本号后，将 `dev` 合并到 `main` 并推送（或在 GitHub 提 `dev -> main` 的 PR 点击合并），只要包含桌面端变更就会自动打包并发布到阿里云；
2. **GitHub 网页一键点发**：打开 GitHub -> **Actions -> Build & Release Desktop (CD) -> Run workflow**，可自定义版本号、手写更新日志与是否开启强制更新。

流水线变绿后，所有已安装用户（含你自己）打开软件或点「检查更新」，即可自动从阿里云 200M 带宽高速覆盖升级！

---

## 日常运维与备份速查

```bash
# 代码发新版后，在服务器上 5 秒更新后端镜像：
cd /opt/musicfree
docker compose -f deploy/docker-compose.yml --env-file deploy/.env pull server
docker compose -f deploy/docker-compose.yml --env-file deploy/.env up -d

# 查看实时运行日志：
docker compose -f deploy/docker-compose.yml logs -f server

# 随时导出 PostgreSQL 全量备份（方便一年后无痛迁机）：
docker exec musicfree-postgres pg_dump -U musicfree musicfree > /opt/musicfree_backup_$(date +%F).sql
```
