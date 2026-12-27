/**
 * =============================================================================
 * 客户端新版本发现与一键下载安装弹窗组件（UpdateModal）
 * 核心体验：
 *   - 遵循 MusicFree 单色暗黑极简质感，清晰展示新旧版本号、更新说明与包体大小；
 *   - 在 Tauri 原生环境内直接调用 Rust 原生命令流式高速下载（200M 云端直连）+
 *     实时进度条 + SHA-256 完整性校验 + 自动拉起安装程序覆盖升级；
 *   - 支持「稍后提醒」「跳过此版本」及关键修复时的「强制更新」保护。
 * =============================================================================
 */

import { useEffect, useState } from 'react';
import { ArrowRight, Download, Loader2, ShieldCheck, Sparkles, X } from 'lucide-react';
import { api, type AppReleaseInfo } from '../lib/api';
import { formatBytes, setSkippedVersion } from '../lib/version';

interface UpdateModalProps {
  open: boolean;
  currentVersion: string;
  release: AppReleaseInfo | null;
  onClose: () => void;
  onNotify: (msg: string) => void;
}

interface UpdateProgressEvent {
  downloaded: number;
  total: number;
  percent: number;
}

const isTauriRuntime = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export function UpdateModal({
  open,
  currentVersion,
  release,
  onClose,
  onNotify,
}: UpdateModalProps) {
  const [downloading, setDownloading] = useState(false);
  const [progress, setProgress] = useState<UpdateProgressEvent>({ downloaded: 0, total: 0, percent: 0 });
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setErrorMsg(null);
    setDownloading(false);
    setProgress({ downloaded: 0, total: release?.size_bytes || 0, percent: 0 });
  }, [open, release]);

  useEffect(() => {
    if (!open || release?.force_update || downloading) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, release, downloading, onClose]);

  if (!open || !release) return null;

  const downloadUrl = api.app.downloadUrl(release.download_path);

  const handleInstallNow = async () => {
    setErrorMsg(null);
    if (!isTauriRuntime()) {
      window.open(downloadUrl, '_blank', 'noopener,noreferrer');
      onNotify('已开始在浏览器下载新版安装包');
      return;
    }

    setDownloading(true);
    setProgress({ downloaded: 0, total: release.size_bytes, percent: 0 });
    let unlisten: (() => void) | null = null;

    try {
      const [{ invoke }, { listen }] = await Promise.all([
        import('@tauri-apps/api/core'),
        import('@tauri-apps/api/event'),
      ]);

      unlisten = await listen<UpdateProgressEvent>('update-progress', (ev) => {
        setProgress(ev.payload);
      });

      await invoke('download_and_install_update', {
        url: downloadUrl,
        filename: release.filename,
        expectedSha256: release.sha256,
      });

      onNotify('下载校验完成，正在启动新版安装程序…');
    } catch (err) {
      const msg = typeof err === 'string' ? err : err instanceof Error ? err.message : '下载更新失败，请稍后重试';
      setErrorMsg(msg);
      setDownloading(false);
    } finally {
      if (unlisten) unlisten();
    }
  };

  const handleSkipVersion = () => {
    setSkippedVersion(release.version);
    onNotify(`已跳过 v${release.version}，可随时在右上角菜单手动检查更新`);
    onClose();
  };

  const noteLines = release.notes
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);

  return (
    <div
      className="modal-backdrop"
      onClick={() => {
        if (!release.force_update && !downloading) onClose();
      }}
    >
      <div
        className="update-modal"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
      >
        {!release.force_update && !downloading && (
          <button className="modal-close" onClick={onClose} title="关闭 (Esc)">
            <X size={16} />
          </button>
        )}

        <div className="auth-header">
          <div className="ai-cfg-badge">
            <Sparkles size={18} />
          </div>
          <div>
            <div className="auth-title">发现新版本 MusicFree</div>
            <div className="update-ver-row">
              <span className="update-ver-pill">
                v{currentVersion}
                <ArrowRight size={12} />
                <b>v{release.version}</b>
              </span>
              <span className="update-size-hint">{formatBytes(release.size_bytes)}</span>
              {release.force_update && <span className="update-force-pill">重要更新</span>}
            </div>
          </div>
        </div>

        <div className="update-notes-box">
          <div className="update-notes-title">本次更新内容</div>
          <div className="update-notes-list">
            {noteLines.length > 0 ? (
              noteLines.map((line, i) => <p key={i}>{line}</p>)
            ) : (
              <p>体验优化与稳定性提升</p>
            )}
          </div>
        </div>

        {downloading && (
          <div className="update-progress-wrap">
            <div className="update-progress-head">
              <span>正在从云端高速下载并校验…</span>
              <span className="mono">
                {progress.percent}% · {formatBytes(progress.downloaded)} / {formatBytes(progress.total || release.size_bytes)}
              </span>
            </div>
            <div className="update-progress-rail">
              <div className="update-progress-fill" style={{ width: `${progress.percent}%` }} />
            </div>
          </div>
        )}

        {errorMsg && <div className="auth-error">{errorMsg}</div>}

        <div className="update-security-note">
          <ShieldCheck size={14} />
          <span>自动进行 SHA-256 完整性校验，覆盖升级不会丢失你的登录与歌单</span>
        </div>

        <div className="update-actions">
          {!release.force_update && !downloading && (
            <>
              <button type="button" className="btn-soft" onClick={handleSkipVersion}>
                跳过此版本
              </button>
              <button type="button" className="btn-soft" onClick={onClose}>
                稍后提醒
              </button>
            </>
          )}
          <button
            type="button"
            className="btn-primary lg"
            style={{ marginLeft: 'auto' }}
            disabled={downloading}
            onClick={handleInstallNow}
          >
            {downloading ? <Loader2 size={15} className="spin" /> : <Download size={15} />}
            {downloading ? '正在下载安装…' : '立即更新并安装'}
          </button>
        </div>
      </div>
    </div>
  );
}
