/**
 * =============================================================================
 * 语义化版本号比对与更新偏好工具（version.ts）
 * =============================================================================
 */

const SKIPPED_VERSION_KEY = 'musicfree.update.skipped_version';

/** Web 预览态兜底版本号（Tauri 桌面端会实时读取内置 CARGO_PKG_VERSION） */
export const FALLBACK_APP_VERSION = '1.0.0';

/** 解析三段式语义化版本号，例如 "v1.2.3" -> [1, 2, 3] */
function parseSemver(raw: string): [number, number, number] {
  const clean = raw.trim().replace(/^[vV]/, '');
  const parts = clean.split('.').map((n) => Number.parseInt(n, 10));
  return [
    Number.isFinite(parts[0]) ? parts[0] : 0,
    Number.isFinite(parts[1]) ? parts[1] : 0,
    Number.isFinite(parts[2]) ? parts[2] : 0,
  ];
}

/** 判断远程版本是否严格高于本地当前版本 */
export function isNewerVersion(remote: string, local: string): boolean {
  const [rMaj, rMin, rPat] = parseSemver(remote);
  const [lMaj, lMin, lPat] = parseSemver(local);
  if (rMaj !== lMaj) return rMaj > lMaj;
  if (rMin !== lMin) return rMin > lMin;
  return rPat > lPat;
}

/** 将字节数格式化为易读体积字符串（例如 3.8 MB） */
export function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function getSkippedVersion(): string | null {
  return localStorage.getItem(SKIPPED_VERSION_KEY);
}

export function setSkippedVersion(version: string): void {
  localStorage.setItem(SKIPPED_VERSION_KEY, version.trim());
}

export function clearSkippedVersion(): void {
  localStorage.removeItem(SKIPPED_VERSION_KEY);
}
