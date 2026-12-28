/**
 * =============================================================================
 * 网易云风格「下载管理」页面组件（DownloadsView）
 * 设计目标：
 *   1. 对标网易云桌面端下载中心体验，划分为「已下载」与「正在下载」两个清爽子视图；
 *   2. 「正在下载」实时展示每首歌的线性进度条、百分比、已下载/总体积与实时网速，
 *      彻底解决只能盯着小转圈干等的问题；下载失败可一键重试或移除；
 *   3. 「已下载」直读本机磁盘索引，点击任意行直接 0 流量离线播放，支持播放全部、
 *      打开下载目录、定位选中本地文件与安全删除本地歌曲。
 * =============================================================================
 */

import { useEffect, useMemo, useState } from 'react';
import {
  AlertCircle,
  Disc3,
  Download,
  FolderOpen,
  Play,
  RefreshCw,
  Trash2,
  X,
} from 'lucide-react';
import type { MusicSource, Track } from '../lib/api';
import {
  formatTransferSpeed,
  type DownloadedTrackRecord,
} from '../lib/audioEngine';
import { formatMs } from '../lib/lrc';
import { formatBytes } from '../lib/version';
import { ArtistLinks } from './ArtistLinks';

/** 正在下载或失败待重试的单曲任务状态 */
export interface ActiveDownloadTask {
  track: Track;
  status: 'downloading' | 'error';
  downloaded: number;
  total: number;
  percent: number;
  speedBps: number;
  error?: string;
}

type DownloadsSubTab = 'done' | 'active';

interface DownloadsViewProps {
  downloadedTracks: DownloadedTrackRecord[];
  activeTasks: ActiveDownloadTask[];
  downloadsDir: string;
  initialSubTab?: DownloadsSubTab;
  currentTrackId?: string;
  playing: boolean;
  onPlayList: (tracks: Track[], index: number) => void;
  onOpenArtist: (name: string) => void;
  onOpenDownloadsFolder: () => void;
  onRevealFile: (record: DownloadedTrackRecord) => void;
  onDeleteDownloaded: (record: DownloadedTrackRecord) => void;
  onRetryTask: (track: Track) => void;
  onDismissTask: (trackId: string) => void;
  onRefreshList: () => void;
}

/** 音质内联纤细描边标签样式 */
function qualityInlineClass(label: string): string {
  if (label.includes('母带') || label.includes('Hi-Res')) return 'q-tag hi';
  if (label.includes('无损')) return 'q-tag sq';
  return 'q-tag';
}

/** 将本机持久化下载档案转换为播放器标准 Track 结构 */
function recordToTrack(rec: DownloadedTrackRecord): Track {
  const validSources: MusicSource[] = ['netease', 'qq', 'kuwo', 'migu'];
  const source: MusicSource = validSources.includes(rec.source as MusicSource)
    ? (rec.source as MusicSource)
    : 'netease';
  return {
    id: rec.track_id,
    source,
    source_id: rec.source_id,
    title: rec.title,
    artists: rec.artists,
    album: rec.album || '本地已下载',
    duration_ms: rec.duration_ms || 0,
    cover_url: rec.cover_url ?? null,
    quality: rec.ext === 'flac' ? 'lossless' : 'high',
    quality_label: rec.quality_label || (rec.ext === 'flac' ? 'SQ 无损' : 'HQ 高品'),
    ext: rec.ext || 'mp3',
  };
}

export function DownloadsView({
  downloadedTracks,
  activeTasks,
  downloadsDir,
  initialSubTab,
  currentTrackId,
  playing,
  onPlayList,
  onOpenArtist,
  onOpenDownloadsFolder,
  onRevealFile,
  onDeleteDownloaded,
  onRetryTask,
  onDismissTask,
  onRefreshList,
}: DownloadsViewProps) {
  const hasRunning = activeTasks.some((t) => t.status === 'downloading');
  const [subTab, setSubTab] = useState<DownloadsSubTab>(() => {
    if (initialSubTab) return initialSubTab;
    return activeTasks.length > 0 && downloadedTracks.length === 0 ? 'active' : 'done';
  });

  // 外部明确要求切入某个子标签时（例如点击左侧进度胶囊直达「正在下载」）立即同步
  useEffect(() => {
    if (initialSubTab) {
      setSubTab(initialSubTab);
    }
  }, [initialSubTab]);

  // 每次进入页面时顺手校对一次本地目录，确保用户在资源管理器里手工删掉的文件及时同步
  useEffect(() => {
    onRefreshList();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const playableTracks = useMemo(
    () => downloadedTracks.map(recordToTrack),
    [downloadedTracks],
  );

  const totalSizeBytes = useMemo(
    () => downloadedTracks.reduce((sum, item) => sum + (item.size_bytes || 0), 0),
    [downloadedTracks],
  );

  return (
    <div className="downloads-page">
      {/* 顶部纯净标题与操作栏 */}
      <header className="dl-header">
        <div className="dl-header-left">
          <h1 className="page-title">下载管理</h1>
          <div className="dl-header-meta">
            <span>已下载 {downloadedTracks.length} 首</span>
            {totalSizeBytes > 0 && (
              <>
                <span className="dot-sep">·</span>
                <span className="mono">共占用 {formatBytes(totalSizeBytes)}</span>
              </>
            )}
            {downloadsDir && (
              <>
                <span className="dot-sep">·</span>
                <span className="dl-dir-text" title={downloadsDir}>
                  保存目录：{downloadsDir}
                </span>
              </>
            )}
          </div>
        </div>

        <div className="dl-header-actions">
          <button
            type="button"
            className="btn-primary lg"
            disabled={playableTracks.length === 0}
            onClick={() => onPlayList(playableTracks, 0)}
          >
            <Play size={15} fill="currentColor" />
            播放全部
          </button>
          <button
            type="button"
            className="btn-soft lg"
            onClick={onOpenDownloadsFolder}
            title="在资源管理器中打开保存文件夹"
          >
            <FolderOpen size={15} />
            打开目录
          </button>
        </div>
      </header>

      {/* 二级标签切换（复用歌手页同款极简单色标签条） */}
      <div className="artist-tabs">
        <button
          type="button"
          className={`artist-tab ${subTab === 'done' ? 'active' : ''}`}
          onClick={() => setSubTab('done')}
        >
          已下载 <span className="mono artist-tab-cnt">{downloadedTracks.length}</span>
        </button>
        <button
          type="button"
          className={`artist-tab ${subTab === 'active' ? 'active' : ''}`}
          onClick={() => setSubTab('active')}
        >
          {hasRunning && <span className="dl-live-dot" />}
          正在下载 <span className="mono artist-tab-cnt">{activeTasks.length}</span>
        </button>
      </div>

      {/* 子视图 1：已下载歌曲（点击直接 0 流量离线播放） */}
      {subTab === 'done' && (
        downloadedTracks.length === 0 ? (
          <div className="empty-stage compact">
            <div className="empty-icon">
              <Download size={24} />
            </div>
            <div className="empty-title">还没有已下载的歌曲</div>
            <div className="empty-desc">
              点击任意歌曲右侧的下载图标，即可高速保存到本机，离线也能直接播放。
            </div>
          </div>
        ) : (
          <div className="track-table">
            <div className="track-header dl-track-grid">
              <span style={{ textAlign: 'center' }}>#</span>
              <span>标题</span>
              <span>格式 / 大小</span>
              <span style={{ textAlign: 'right' }}>操作</span>
              <span style={{ textAlign: 'right' }}>时长</span>
            </div>
            <div className="track-list">
              {downloadedTracks.map((rec, idx) => {
                const track = playableTracks[idx];
                const isCur = currentTrackId === rec.track_id;
                return (
                  <div
                    key={rec.saved_path}
                    className={`track-card dl-track-grid ${isCur ? 'active' : ''}`}
                    onClick={() => onPlayList(playableTracks, idx)}
                  >
                    <div className="track-idx">
                      {isCur && playing ? (
                        <span className="eq-bars">
                          <i />
                          <i />
                          <i />
                        </span>
                      ) : (
                        String(idx + 1).padStart(2, '0')
                      )}
                    </div>

                    <div className="track-title-cell">
                      <div className="cover-wrap">
                        {rec.cover_url ? (
                          <img
                            src={rec.cover_url}
                            alt=""
                            onError={(e) => {
                              e.currentTarget.style.display = 'none';
                            }}
                          />
                        ) : (
                          <Disc3 size={20} className="muted-icon" />
                        )}
                        <div className="cover-play-overlay">
                          <Play size={16} fill="currentColor" />
                        </div>
                      </div>
                      <div style={{ minWidth: 0 }}>
                        <div className="t-name">{rec.title}</div>
                        <div className="t-sub-row">
                          <span className={qualityInlineClass(track.quality_label)}>
                            {track.quality_label}
                          </span>
                          <ArtistLinks artists={rec.artists} onOpenArtist={onOpenArtist} />
                        </div>
                      </div>
                    </div>

                    <div className="dl-size-col mono">
                      <span className="dl-ext-badge">{rec.ext.toUpperCase()}</span>
                      <span>{formatBytes(rec.size_bytes)}</span>
                    </div>

                    <div className="action-cell" onClick={(e) => e.stopPropagation()}>
                      <button
                        type="button"
                        className="icon-btn"
                        title="在文件夹中定位"
                        onClick={() => onRevealFile(rec)}
                      >
                        <FolderOpen size={16} />
                      </button>
                      <button
                        type="button"
                        className="icon-btn dl-del-btn"
                        title="删除本地文件"
                        onClick={() => onDeleteDownloaded(rec)}
                      >
                        <Trash2 size={16} />
                      </button>
                    </div>

                    <div className="mono track-time">
                      {rec.duration_ms > 0 ? formatMs(rec.duration_ms) : '--:--'}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )
      )}

      {/* 子视图 2：正在下载任务队列（实时进度条 + 百分比 + 实时速度 + 失败重试） */}
      {subTab === 'active' && (
        activeTasks.length === 0 ? (
          <div className="empty-stage compact">
            <div className="empty-icon">
              <Download size={24} />
            </div>
            <div className="empty-title">当前没有正在下载的任务</div>
            <div className="empty-desc">
              在发现页、歌单或搜索列表中点击下载按钮，实时进度和速度会显示在这里。
            </div>
          </div>
        ) : (
          <div className="dl-task-list">
            {activeTasks.map((task) => {
              const isErr = task.status === 'error';
              const hasTotal = task.total > 0;
              const pct = hasTotal ? Math.min(100, Math.max(0, task.percent)) : 0;
              return (
                <div
                  key={task.track.id}
                  className={`dl-task-card ${isErr ? 'is-error' : ''}`}
                >
                  <div className="dl-task-cover">
                    {task.track.cover_url ? (
                      <img
                        src={task.track.cover_url}
                        alt=""
                        onError={(e) => {
                          e.currentTarget.style.display = 'none';
                        }}
                      />
                    ) : (
                      <Disc3 size={20} className="muted-icon" />
                    )}
                  </div>

                  <div className="dl-task-main">
                    <div className="dl-task-top">
                      <div className="dl-task-title-wrap">
                        <span className="t-name">{task.track.title}</span>
                        <span className={qualityInlineClass(task.track.quality_label)}>
                          {task.track.quality_label}
                        </span>
                      </div>
                      <div className="dl-task-artist">{task.track.artists}</div>
                    </div>

                    {isErr ? (
                      <div className="dl-task-error-row">
                        <AlertCircle size={14} />
                        <span>{task.error || '下载失败，请点击右侧重试'}</span>
                      </div>
                    ) : (
                      <>
                        <div className="dl-progress-rail">
                          <div
                            className={`dl-progress-fill ${!hasTotal ? 'indeterminate' : ''}`}
                            style={hasTotal ? { width: `${pct}%` } : undefined}
                          />
                        </div>
                        <div className="dl-meta-row mono">
                          <span>
                            {hasTotal
                              ? `${pct}% · ${formatBytes(task.downloaded)} / ${formatBytes(task.total)}`
                              : task.downloaded > 0
                                ? `已下载 ${formatBytes(task.downloaded)}`
                                : '正在准备音频流…'}
                          </span>
                          <span className="dl-speed-text">
                            {formatTransferSpeed(task.speedBps)}
                          </span>
                        </div>
                      </>
                    )}
                  </div>

                  <div className="dl-task-ops">
                    {isErr ? (
                      <>
                        <button
                          type="button"
                          className="btn-soft"
                          onClick={() => onRetryTask(task.track)}
                          title="重新下载"
                        >
                          <RefreshCw size={14} />
                          重试
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          onClick={() => onDismissTask(task.track.id)}
                          title="移除任务"
                        >
                          <X size={16} />
                        </button>
                      </>
                    ) : (
                      <span className="dl-pct-badge mono">{hasTotal ? `${pct}%` : '下载中'}</span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )
      )}
    </div>
  );
}
