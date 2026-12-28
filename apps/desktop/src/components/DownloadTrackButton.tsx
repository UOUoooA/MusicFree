/**
 * =============================================================================
 * 全站通用无损歌曲下载按钮组件（DownloadTrackButton）
 * 职责：统一提供「未下载 -> 旋转下载中 -> 已保存本机」三态克制微交互。
 * =============================================================================
 */

import { Check, Download, Loader2 } from 'lucide-react';
import type { Track } from '../lib/api';

interface DownloadTrackButtonProps {
  track: Track;
  downloading: boolean;
  downloaded: boolean;
  onDownload: (track: Track) => void;
  size?: number;
}

export function DownloadTrackButton({
  track,
  downloading,
  downloaded,
  onDownload,
  size = 16,
}: DownloadTrackButtonProps) {
  return (
    <button
      type="button"
      className={`icon-btn ${downloaded ? 'downloaded-btn' : ''}`}
      disabled={downloading}
      title={downloading ? '正在下载到本地…' : downloaded ? '已下载到我的音乐，点击重新保存' : '下载到本地'}
      onClick={(e) => {
        e.stopPropagation();
        onDownload(track);
      }}
    >
      {downloading ? (
        <Loader2 size={size} className="spin" />
      ) : downloaded ? (
        <Check size={size} />
      ) : (
        <Download size={size} />
      )}
    </button>
  );
}
