/**
 * =============================================================================
 * MusicFree Desktop 主应用入口组件（App.tsx）
 * 核心设计原则（纯粹听歌体验 + 高级纯净单色暗黑）：
 *   1. 通顶左侧栏：清晰划分为「发现 / AI 推荐 / 歌词」「我的音乐（我喜欢的音乐、最近播放）」
 *      与「创建的歌单（仅展示自建歌单，彻底消除重复入口）」，移除左下角开发者监控卡片；
 *   2. 顶部舒展导航栏：左对齐 `<` 返回与搜索框，右上角圆形头像 + 悬浮个人名片（节点设置收于此）；
 *   3. 列表与主舞台回归绝对纯净深碳灰底色，彻底消除全屏浑浊雾霾，仅在歌单头图做局部柔光溶底；
 *   4. 全宽精密播放控制台：循环/单曲/随机切换、音质微标、快捷进歌单与右侧滑出播放队列抽屉。
 * =============================================================================
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  BarChart3,
  ChevronDown,
  ChevronLeft,
  Clock3,
  Compass,
  Disc3,
  Download,
  FolderOpen,
  HardDrive,
  Heart,
  ListMusic,
  ListOrdered,
  Loader2,
  LogOut,
  Maximize2,
  Mic2,
  Minus,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Repeat,
  Repeat1,
  Search,
  Server,
  ShieldOff,
  Shuffle,
  SkipBack,
  SkipForward,
  Sparkles,
  Upload,
  User,
  Volume2,
  X,
} from 'lucide-react';
import { AiStudioView } from './components/AiStudioView';
import { ArtistLinks } from './components/ArtistLinks';
import { ArtistView } from './components/ArtistView';
import { AuthModal } from './components/AuthModal';
import { DiscoverView } from './components/DiscoverView';
import { DownloadsView, type ActiveDownloadTask } from './components/DownloadsView';
import { DownloadTrackButton } from './components/DownloadTrackButton';
import { HistoryView } from './components/HistoryView';
import { PlaylistView } from './components/PlaylistView';
import { QueueDrawer, type PlayMode } from './components/QueueDrawer';
import { SleepTimerControl } from './components/SleepTimerControl';
import { UpdateModal } from './components/UpdateModal';
import {
  api,
  ApiError,
  clearAuthTokens,
  DEFAULT_SERVER_URL,
  getAccessToken,
  getServerBaseUrl,
  resetServerBaseUrl,
  setOnAuthExpired,
  setServerBaseUrl,
  type AppReleaseInfo,
  type ArtistCard,
  type ArtistDetail,
  type DiscoverPayload,
  type FavoriteRecord,
  type HealthStatus,
  type MusicSource,
  type PlaylistSummary,
  type SourceSearchStat,
  type Track,
  type UserProfile,
} from './lib/api';
import { findActiveLyricIndex, formatMs, formatSec, type LyricLine, parseLrc } from './lib/lrc';
import {
  clearSleepTimerState,
  computeFadeGain,
  createCountdownState,
  createEndOfTrackState,
  extendSleepTimerState,
  getRemainingMs,
  loadSleepTimerState,
  saveSleepTimerState,
  shouldStopOnTrackEnd,
  SLEEP_TIMER_EXTEND_MINUTES,
  SLEEP_TIMER_FADE_MS,
  updateFinishTrackOption,
  type SleepTimerState,
} from './lib/sleepTimer';
import {
  clearSkippedVersion,
  FALLBACK_APP_VERSION,
  formatBytes,
  getSkippedVersion,
  isNewerVersion,
} from './lib/version';
import {
  clearAudioCache,
  deleteDownloadedTrack,
  downloadTrackToLocal,
  getAudioCacheStats,
  initLocalAudioProxy,
  listDownloadedTracks,
  listenTrackDownloadProgress,
  openDownloadsFolder,
  preloadTrackToLocalCache,
  resolvePlayableAudioUrl,
  revealDownloadedFile,
  type AudioCacheStats,
  type DownloadedTrackRecord,
} from './lib/audioEngine';

/** 主舞台视图标签联合类型（歌词改为独立覆盖浮层，新增真实歌手主页与下载管理） */
type Tab = 'discover' | 'search' | 'artist' | 'playlists' | 'favorites' | 'history' | 'downloads' | 'ai' | 'backend';

/** 支持的音源筛选定义 */
const ALL_SOURCES: { id: MusicSource; label: string }[] = [
  { id: 'netease', label: '网易云' },
  { id: 'qq', label: 'QQ 音乐' },
  { id: 'kuwo', label: '酷我' },
  { id: 'migu', label: '咪咕' },
];

/** 判定当前是否运行于 Tauri 原生桌面容器内 */
const isTauriRuntime = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** 当前曲目收听会话状态，用于防重且精准上报播放时长 */
interface PlaySession {
  track: Track;
  maxTimeSec: number;
  reported: boolean;
}

/** 音质内联纤细描边标签样式 */
function qualityInlineClass(label: string): string {
  if (label.includes('母带') || label.includes('Hi-Res')) return 'q-tag hi';
  if (label.includes('无损')) return 'q-tag sq';
  return 'q-tag';
}

/** 汇总歌单总时长 */
function formatTotalDuration(tracks: Track[]): string {
  const totalSec = Math.round(tracks.reduce((acc, t) => acc + (t.duration_ms || 0), 0) / 1000);
  if (totalSec <= 0) return '';
  const mins = Math.max(1, Math.round(totalSec / 60));
  if (mins < 60) return `${mins} 分钟`;
  const h = Math.floor(mins / 60);
  const rem = mins % 60;
  return rem > 0 ? `${h} 小时 ${rem} 分钟` : `${h} 小时`;
}

export default function App() {
  const [tab, setTab] = useState<Tab>('discover');
  const [navHistory, setNavHistory] = useState<Tab[]>([]);
  const [query, setQuery] = useState('');
  const [activeSearchQuery, setActiveSearchQuery] = useState('');
  const [selectedSources, setSelectedSources] = useState<MusicSource[]>(['netease', 'qq', 'kuwo', 'migu']);
  const [tracks, setTracks] = useState<Track[]>([]);
  const [searchArtists, setSearchArtists] = useState<ArtistCard[]>([]);
  const [sourceStats, setSourceStats] = useState<SourceSearchStat[]>([]);
  const [searching, setSearching] = useState(false);

  // 真实歌手主页状态（含并发请求序号防竞态覆盖）
  const [artistDetail, setArtistDetail] = useState<ArtistDetail | null>(null);
  const [artistLoading, setArtistLoading] = useState(false);
  const [artistError, setArtistError] = useState<string | null>(null);
  const artistReqSeqRef = useRef(0);

  // 发现页真实三层唱片画廊数据与双区独立「换一批」批次索引
  const [discoverData, setDiscoverData] = useState<DiscoverPayload | null>(null);
  const [discoverBatch, setDiscoverBatch] = useState(0);
  const [discoverHeroBatch, setDiscoverHeroBatch] = useState(0);
  const [discoverLoading, setDiscoverLoading] = useState(false);

  // 账号、右上角悬浮菜单、歌单直出与通用「添加到歌单」选择器
  const [user, setUser] = useState<UserProfile | null>(null);
  const [authOpen, setAuthOpen] = useState(false);
  const [accountMenuOpen, setAccountMenuOpen] = useState(false);
  const [playlists, setPlaylists] = useState<PlaylistSummary[]>([]);
  const [selectedPlaylistId, setSelectedPlaylistId] = useState<string | null>(null);
  const [quickCreatingPl, setQuickCreatingPl] = useState(false);
  const [quickPlName, setQuickPlName] = useState('');
  const [pickerTrack, setPickerTrack] = useState<Track | null>(null);
  const [historyRefreshTick, setHistoryRefreshTick] = useState(0);
  const [favorites, setFavorites] = useState<FavoriteRecord[]>([]);
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [serverInput, setServerInput] = useState(getServerBaseUrl());
  const [devServerUnlocked, setDevServerUnlocked] = useState(false);
  const [toast, setToast] = useState<string | null>(null);

  // 客户端版本检查更新 & 管理员端内发版状态
  const [appVersion, setAppVersion] = useState(FALLBACK_APP_VERSION);
  const [cloudLatestRelease, setCloudLatestRelease] = useState<AppReleaseInfo | null>(null);
  const [availableUpdate, setAvailableUpdate] = useState<AppReleaseInfo | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [relVersion, setRelVersion] = useState('');
  const [relNotes, setRelNotes] = useState('');
  const [relForce, setRelForce] = useState(false);
  const [relFile, setRelFile] = useState<File | null>(null);
  const [relUploading, setRelUploading] = useState(false);

  // 本地音频热缓存统计与下载管理状态（持久化已下载曲库 + 实时正在下载队列）
  const [cacheStats, setCacheStats] = useState<AudioCacheStats | null>(null);
  const [downloadedTracks, setDownloadedTracks] = useState<DownloadedTrackRecord[]>([]);
  const [downloadTasks, setDownloadTasks] = useState<ActiveDownloadTask[]>([]);
  const [downloadsSubTabHint, setDownloadsSubTabHint] = useState<'done' | 'active' | undefined>(undefined);

  const downloadingIds = useMemo(
    () => new Set(downloadTasks.filter((t) => t.status === 'downloading').map((t) => t.track.id)),
    [downloadTasks],
  );
  const downloadedIds = useMemo(
    () => new Set(downloadedTracks.map((d) => d.track_id)),
    [downloadedTracks],
  );
  const downloadedFilenameById = useMemo(
    () => new Map(downloadedTracks.map((d) => [d.track_id, d.filename])),
    [downloadedTracks],
  );
  const runningDownloads = useMemo(
    () => downloadTasks.filter((t) => t.status === 'downloading'),
    [downloadTasks],
  );

  // 播放器状态、播放模式与右侧播放队列抽屉
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const activeLyricRef = useRef<HTMLDivElement | null>(null);
  const userRef = useRef<UserProfile | null>(null);
  const modalBlockingSpaceRef = useRef(false);
  const playSessionRef = useRef<PlaySession | null>(null);
  const preloadedNextKeyRef = useRef<string | null>(null);

  const [playlist, setPlaylist] = useState<Track[]>([]);
  const [currentIndex, setCurrentIndex] = useState(-1);
  const [playMode, setPlayMode] = useState<PlayMode>('loop');
  const [queueOpen, setQueueOpen] = useState(false);
  const [lyricsOpen, setLyricsOpen] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [buffering, setBuffering] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [volume, setVolume] = useState(0.85);
  const [lyrics, setLyrics] = useState<LyricLine[]>([]);
  const [showTranslation, setShowTranslation] = useState(true);
  const [sleepTimer, setSleepTimer] = useState<SleepTimerState>(() => loadSleepTimerState());
  const [sleepTimerOpen, setSleepTimerOpen] = useState(false);
  const [sleepNowMs, setSleepNowMs] = useState(() => Date.now());

  const currentTrack = currentIndex >= 0 ? playlist[currentIndex] : null;
  const sleepTimerRef = useRef<SleepTimerState>(sleepTimer);
  const volumeRef = useRef(volume);
  const fadeBypassedRef = useRef(false);
  const currentTrackRef = useRef<Track | null>(currentTrack);
  const sleepRemainingMs = getRemainingMs(sleepTimer, sleepNowMs);
  const favIdSet = useMemo(() => new Set(favorites.map((f) => f.track_id)), [favorites]);
  const activeLyricIdx = useMemo(() => findActiveLyricIndex(lyrics, currentTime), [lyrics, currentTime]);
  const hasTranslation = useMemo(() => lyrics.some((l) => Boolean(l.trans)), [lyrics]);

  // 仅自建歌单（排除系统默认「我喜欢的音乐」，避免与「我的音乐 → 我喜欢的音乐」重复）
  const customPlaylists = useMemo(() => playlists.filter((p) => !p.is_favorite), [playlists]);

  // 严格权限隔离：普通用户默认恒定连接线上服务且看不到节点配置，仅管理员（role === 'admin'）或开发者应急热键可修改
  const isAdmin = user?.role === 'admin';
  const canManageServer = isAdmin || devServerUnlocked;

  useEffect(() => {
    userRef.current = user;
  }, [user]);

  useEffect(() => {
    currentTrackRef.current = currentTrack;
  }, [currentTrack]);

  useEffect(() => {
    sleepTimerRef.current = sleepTimer;
  }, [sleepTimer]);

  /** 原子更新睡眠定时状态并持久化至本机 localStorage */
  const updateSleepTimer = useCallback(
    (updater: (prev: SleepTimerState) => SleepTimerState) => {
      setSleepTimer((prev) => {
        const next = updater(prev);
        sleepTimerRef.current = next;
        saveSleepTimerState(next);
        return next;
      });
    },
    [],
  );

  useEffect(() => {
    modalBlockingSpaceRef.current = authOpen || pickerTrack !== null || updateModalOpen;
  }, [authOpen, pickerTrack, updateModalOpen]);

  /** 展示顶部浮层 Toast 提示 */
  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3200);
  }, []);

  /** 控制 Tauri 无边框窗口的最小化 / 最大化 / 关闭 */
  const winAction = async (action: 'min' | 'max' | 'close') => {
    if (!isTauriRuntime()) return;
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    const win = getCurrentWindow();
    if (action === 'min') await win.minimize();
    else if (action === 'max') await win.toggleMaximize();
    else await win.close();
  };

  /** 拉取发现页真实高清唱片画廊（融合用户听歌画像 + 双区独立换一批） */
  const loadDiscover = useCallback(async (batch: number, heroBatch: number) => {
    setDiscoverLoading(true);
    try {
      const res = await api.discover(batch, heroBatch);
      if (res.code === 0 && res.data) {
        setDiscoverData(res.data);
      }
    } catch {
      /* 后端未启动时保持优雅降级提示 */
    } finally {
      setDiscoverLoading(false);
    }
  }, []);

  /** 拉取后端健康检查与当前上下文的收藏列表 */
  const refreshSystem = useCallback(async () => {
    try {
      const h = await api.health();
      if (h.code === 0 && h.data) setHealth(h.data);
    } catch {
      setHealth(null);
    }
    try {
      const f = await api.listFavorites();
      if (f.code === 0 && f.data) setFavorites(f.data);
    } catch {
      /* 后端暂未就绪时静默忽略 */
    }
  }, []);

  /** 同步个人歌单列表，并顺带刷新收藏态保证数据一致 */
  const refreshUserPlaylists = useCallback(async () => {
    if (!userRef.current && !getAccessToken()) {
      setPlaylists([]);
      return;
    }
    try {
      const [plRes, favRes] = await Promise.all([api.playlists.list(), api.listFavorites()]);
      if (plRes.data) setPlaylists(plRes.data);
      if (favRes.data) setFavorites(favRes.data);
    } catch {
      /* 保持静默容错 */
    }
  }, []);

  /** 检查云端是否有新版客户端可升级（支持启动静默检查与菜单手动点检） */
  const checkAppUpdate = useCallback(
    async (manual: boolean, localVerOverride?: string) => {
      if (manual) setCheckingUpdate(true);
      try {
        const localVer = localVerOverride || appVersion;
        const res = await api.app.version();
        const latest = res.data?.has_release ? res.data.latest || null : null;
        setCloudLatestRelease(latest);

        if (latest && isNewerVersion(latest.version, localVer)) {
          setAvailableUpdate(latest);
          const skipped = getSkippedVersion();
          if (manual || latest.force_update || skipped !== latest.version) {
            if (manual) clearSkippedVersion();
            setUpdateModalOpen(true);
          }
        } else {
          setAvailableUpdate(null);
          if (manual) {
            showToast(`当前已是最新版本（v${localVer}）`);
          }
        }
      } catch {
        if (manual) {
          showToast('检查更新失败，请稍后重试');
        }
      } finally {
        if (manual) setCheckingUpdate(false);
      }
    },
    [appVersion, showToast],
  );

  /** 管理员端内一键上传安装包并发布全员更新 */
  const handlePublishRelease = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!relFile) {
      showToast('请先选择刚打包好的 .exe 或 .msi 安装包');
      return;
    }
    const cleanVer = relVersion.trim().replace(/^[vV]/, '');
    if (!/^\d+\.\d+\.\d+$/.test(cleanVer)) {
      showToast('请填写三段式语义化版本号，例如 1.1.0');
      return;
    }

    setRelUploading(true);
    try {
      const res = await api.app.uploadRelease({
        version: cleanVer,
        notes: relNotes,
        forceUpdate: relForce,
        file: relFile,
      });
      if (res.data) {
        setCloudLatestRelease(res.data);
        setRelFile(null);
        setRelNotes('');
        showToast(`已成功发布 v${res.data.version}，全员打开软件即自动收到更新提示！`);
      }
    } catch (err) {
      showToast(err instanceof ApiError ? err.message : '上传发布失败，请检查网络连接');
    } finally {
      setRelUploading(false);
    }
  };

  /** 刷新本地已下载歌曲列表与磁盘目录信息 */
  const refreshDownloadedTracks = useCallback(async () => {
    const list = await listDownloadedTracks();
    setDownloadedTracks(list);
  }, []);

  /** 启动时恢复登录态、加载发现页三层唱片画廊、读取真实版本号并静默检查更新 */
  useEffect(() => {
    setOnAuthExpired(() => {
      setUser(null);
      setPlaylists([]);
      setAccountMenuOpen(false);
      showToast('登录会话已过期，请重新登录');
    });

    if (getAccessToken()) {
      api.auth
        .me()
        .then((res) => {
          if (res.data) setUser(res.data);
        })
        .catch(() => {
          clearAuthTokens();
          setUser(null);
        });
    }

    refreshSystem();
    loadDiscover(0, 0);
    // 初始化本机 127.0.0.1 音频热缓存代理、已下载曲库索引与磁盘缓存统计
    initLocalAudioProxy().then(() => {
      getAudioCacheStats().then((st) => {
        if (st) setCacheStats(st);
      });
      refreshDownloadedTracks();
    });

    // 订阅 Tauri 原生单曲下载实时进度事件（驱动左侧导航徽标与「下载管理 -> 正在下载」进度条）
    let unlistenDownloadProgress: (() => void) | null = null;
    listenTrackDownloadProgress((ev) => {
      setDownloadTasks((prev) =>
        prev.map((task) =>
          task.track.id === ev.track_id && task.status === 'downloading'
            ? {
                ...task,
                downloaded: ev.downloaded,
                total: ev.total,
                percent: ev.percent,
                speedBps: ev.speed_bps,
              }
            : task,
        ),
      );
    }).then((fn) => {
      unlistenDownloadProgress = fn;
    });

    // 读取 Tauri 内置版本号并在 2.5 秒后静默检查云端是否有新版本
    let updateTimer: number | undefined;
    const initVersionAndCheck = async () => {
      let ver = FALLBACK_APP_VERSION;
      if (isTauriRuntime()) {
        try {
          const { invoke } = await import('@tauri-apps/api/core');
          const v = await invoke<string>('get_app_version');
          if (v) ver = v;
        } catch {
          /* 降级使用默认版本号 */
        }
      }
      setAppVersion(ver);
      updateTimer = window.setTimeout(() => {
        checkAppUpdate(false, ver);
      }, 2500);
    };
    initVersionAndCheck();

    const timer = setInterval(refreshSystem, 15000);
    return () => {
      clearInterval(timer);
      if (updateTimer) clearTimeout(updateTimer);
      if (unlistenDownloadProgress) unlistenDownloadProgress();
      setOnAuthExpired(null);
    };
    // 仅在应用首次挂载时初始化
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** 登录用户变化时同步歌单与收藏库，并立刻按新账号画像刷新发现页 */
  useEffect(() => {
    if (user) {
      refreshUserPlaylists();
    } else {
      setPlaylists([]);
      setSelectedPlaylistId(null);
      refreshSystem();
    }
    setDiscoverBatch(0);
    setDiscoverHeroBatch(0);
    loadDiscover(0, 0);
  }, [user, refreshUserPlaylists, refreshSystem, loadDiscover]);

  /** 每次切回「发现」页时轻量对齐一次推荐（画像未变时后端 <1ms 命中缓存，画像一变自动焕新） */
  useEffect(() => {
    if (tab === 'discover') {
      loadDiscover(discoverBatch, discoverHeroBatch);
    }
    if (tab !== 'backend' && devServerUnlocked) {
      setDevServerUnlocked(false);
    }
    if (tab === 'backend' && !canManageServer) {
      setTab('discover');
    }
    // 仅在视图切换或权限变化时校验，避免翻页重复触发
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tab, canManageServer]);

  /** 点击页面空白处收起右上角账号菜单 */
  useEffect(() => {
    if (!accountMenuOpen) return;
    const onGlobalClick = () => setAccountMenuOpen(false);
    window.addEventListener('click', onGlobalClick);
    return () => window.removeEventListener('click', onGlobalClick);
  }, [accountMenuOpen]);

  /** 全局快捷键（Ctrl+K 搜索，Space 播放/暂停，Q 开关队列，Esc 关闭浮层；隐藏管理员应急热键 Ctrl+Shift+Alt+N） */
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.shiftKey && e.altKey && e.key.toLowerCase() === 'n') {
        e.preventDefault();
        setDevServerUnlocked(true);
        setServerInput(getServerBaseUrl());
        setLyricsOpen(false);
        setTab('backend');
        return;
      }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      } else if (e.key === 'Escape') {
        // 队列内搜索框聚焦时交由搜索框自身优先清空/收起搜索，不误关抽屉
        if ((e.target as HTMLElement | null)?.closest('.qd-search-input')) {
          return;
        }
        setPickerTrack(null);
        setQueueOpen(false);
        setLyricsOpen(false);
        setAccountMenuOpen(false);
        setSleepTimerOpen(false);
      } else if (
        e.code === 'Space' &&
        !modalBlockingSpaceRef.current &&
        !(
          e.target instanceof HTMLInputElement ||
          e.target instanceof HTMLTextAreaElement ||
          (e.target instanceof HTMLElement && e.target.isContentEditable)
        )
      ) {
        e.preventDefault();
        const audio = audioRef.current;
        if (audio && audio.src) {
          if (audio.paused) audio.play().catch(() => {});
          else audio.pause();
        }
      } else if (
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        e.key.toLowerCase() === 'q' &&
        !modalBlockingSpaceRef.current &&
        !(
          e.target instanceof HTMLInputElement ||
          e.target instanceof HTMLTextAreaElement ||
          (e.target instanceof HTMLElement && e.target.isContentEditable)
        )
      ) {
        e.preventDefault();
        setQueueOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  useEffect(() => {
    volumeRef.current = volume;
    if (audioRef.current) audioRef.current.volume = volume;
  }, [volume]);

  useEffect(() => {
    if (lyricsOpen && activeLyricRef.current) {
      activeLyricRef.current.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  }, [activeLyricIdx, lyricsOpen]);

  /** 冲刷并上报当前曲目的播放历史 */
  const flushPlayHistory = useCallback((isTrackEnded = false) => {
    const session = playSessionRef.current;
    if (!session || session.reported || !userRef.current) return;

    const audio = audioRef.current;
    const curSec = audio ? audio.currentTime : 0;
    const bestSec = Math.max(session.maxTimeSec, curSec);
    const minThreshold = isTrackEnded ? 3 : 5;
    if (bestSec < minThreshold) return;

    session.reported = true;
    const playedMs = Math.round(bestSec * 1000);
    api.history
      .record(session.track, playedMs)
      .then(() => {
        setHistoryRefreshTick((tick) => tick + 1);
      })
      .catch(() => {
        /* 历史埋点失败不打断听歌体验 */
      });
  }, []);

  /** 睡眠定时倒计时调度（墙钟差值防降频漂移 + 到期前 5 秒平滑淡出并先停后还原音量） */
  useEffect(() => {
    if (sleepTimer.mode !== 'countdown' || sleepTimer.waitingTrackEnd || sleepTimer.endsAtMs === null) {
      return undefined;
    }

    const restoreAudioVolume = () => {
      if (audioRef.current) audioRef.current.volume = volumeRef.current;
    };

    const finishCountdown = () => {
      const audio = audioRef.current;
      const isPlayingNow = Boolean(audio && !audio.paused && currentTrackRef.current);
      fadeBypassedRef.current = false;

      if (sleepTimerRef.current.finishCurrentTrack && isPlayingNow) {
        restoreAudioVolume();
        updateSleepTimer((prev) => ({ ...prev, waitingTrackEnd: true }));
        showToast('倒计时已到，将在当前歌曲播完后自动暂停');
        return;
      }

      if (audio && !audio.paused) {
        audio.pause();
        restoreAudioVolume();
        flushPlayHistory(false);
        showToast('睡眠定时已到，已自动暂停');
      } else {
        restoreAudioVolume();
        showToast('定时已结束');
      }
      updateSleepTimer((prev) => clearSleepTimerState(prev));
    };

    const applyFadeIfNeeded = (cur: SleepTimerState, remaining: number) => {
      if (remaining > SLEEP_TIMER_FADE_MS) {
        fadeBypassedRef.current = false;
        return;
      }
      if (cur.finishCurrentTrack || fadeBypassedRef.current) return;
      const audio = audioRef.current;
      if (audio && !audio.paused) {
        audio.volume = volumeRef.current * computeFadeGain(remaining);
      }
    };

    const tick = () => {
      const now = Date.now();
      setSleepNowMs(now);
      const cur = sleepTimerRef.current;
      if (cur.mode !== 'countdown' || cur.waitingTrackEnd || cur.endsAtMs === null) return;

      const remaining = getRemainingMs(cur, now);
      if (remaining <= 0) {
        finishCountdown();
        return;
      }
      applyFadeIfNeeded(cur, remaining);
    };

    tick();
    const intervalId = window.setInterval(tick, 200);
    return () => window.clearInterval(intervalId);
  }, [
    sleepTimer.mode,
    sleepTimer.endsAtMs,
    sleepTimer.waitingTrackEnd,
    sleepTimer.finishCurrentTrack,
    flushPlayHistory,
    showToast,
    updateSleepTimer,
  ]);

  /** 跳转到目标主视图并压入历史栈，便于左上角 `<` 精准回退 */
  const navigateTo = useCallback((nextTab: Tab) => {
    setLyricsOpen(false);
    setTab((cur) => {
      if (cur !== nextTab) {
        setNavHistory((hist) => [...hist.slice(-15), cur]);
      }
      return nextTab;
    });
  }, []);

  /** 顶部 `<` 返回按钮：优先沿浏览历史栈后退，栈空则返回发现页 */
  const navigateBack = () => {
    setLyricsOpen(false);
    if (navHistory.length > 0) {
      const prev = navHistory[navHistory.length - 1];
      setNavHistory((hist) => hist.slice(0, -1));
      setTab(prev);
    } else if (tab !== 'discover') {
      setTab('discover');
    }
  };

  /** 按歌手 ID 打开真实歌手主页 */
  const openArtistById = useCallback(
    async (artistId: string) => {
      const seq = ++artistReqSeqRef.current;
      navigateTo('artist');
      setArtistLoading(true);
      setArtistError(null);
      setArtistDetail(null);
      try {
        const res = await api.artists.byId(artistId);
        if (seq !== artistReqSeqRef.current) return;
        if (res.data) setArtistDetail(res.data);
      } catch (err) {
        if (seq !== artistReqSeqRef.current) return;
        setArtistError(err instanceof ApiError ? err.message : '加载歌手档案失败');
      } finally {
        if (seq === artistReqSeqRef.current) setArtistLoading(false);
      }
    },
    [navigateTo],
  );

  /** 按歌手名打开真实歌手主页（供全站任意曲目歌手名一键直达） */
  const openArtistByName = useCallback(
    async (name: string) => {
      const clean = name.trim();
      if (!clean) return;
      const seq = ++artistReqSeqRef.current;
      navigateTo('artist');
      setArtistLoading(true);
      setArtistError(null);
      setArtistDetail(null);
      try {
        const res = await api.artists.byName(clean);
        if (seq !== artistReqSeqRef.current) return;
        if (res.data) setArtistDetail(res.data);
      } catch (err) {
        if (seq !== artistReqSeqRef.current) return;
        setArtistError(err instanceof ApiError ? err.message : `未找到歌手「${clean}」`);
      } finally {
        if (seq === artistReqSeqRef.current) setArtistLoading(false);
      }
    },
    [navigateTo],
  );

  /** 并发检索歌曲与相关真实歌手卡片，并切入搜索结果页 */
  const doSearch = async (kw?: string, overrideSources?: MusicSource[]) => {
    const target = (kw ?? query).trim();
    const sourcesToUse = overrideSources ?? selectedSources;
    if (!target || sourcesToUse.length === 0) return;
    if (kw !== undefined) setQuery(kw);
    setActiveSearchQuery(target);
    navigateTo('search');
    setSearching(true);
    try {
      const [trackRes, artistRes] = await Promise.allSettled([
        api.search(target, sourcesToUse),
        api.artists.search(target, 5),
      ]);
      if (trackRes.status === 'fulfilled' && trackRes.value.code === 0 && trackRes.value.data) {
        setTracks(trackRes.value.data.tracks);
        setSourceStats(trackRes.value.data.source_stats);
      } else if (trackRes.status === 'rejected') {
        throw trackRes.reason;
      }
      if (artistRes.status === 'fulfilled' && artistRes.value.code === 0 && artistRes.value.data) {
        setSearchArtists(artistRes.value.data);
      } else {
        setSearchArtists([]);
      }
    } catch (err) {
      if (err instanceof ApiError) {
        showToast(err.message);
      } else {
        showToast('暂时无法连接音乐服务，请稍后重试');
      }
    } finally {
      setSearching(false);
    }
  };

  /** 发现页首排「为你推荐」换一换 */
  const handleRefreshHero = () => {
    const nextHero = discoverData ? (discoverHeroBatch + 1) % 6 : 0;
    setDiscoverHeroBatch(nextHero);
    loadDiscover(discoverBatch, nextHero);
  };

  /** 发现页「精选唱片」换一批（覆盖全部 8 批 48 张多流派精选唱片，不再只有 3 组） */
  const handleRefreshDiscover = () => {
    const total = discoverData?.total_batches || 8;
    const nextBatch = discoverData ? (discoverBatch + 1) % total : 0;
    setDiscoverBatch(nextBatch);
    loadDiscover(nextBatch, discoverHeroBatch);
  };

  /** 切歌并开始播放（桌面端自动经由本机 127.0.0.1 音频热缓存代理，二播 0 流量秒开） */
  const playTrackList = async (list: Track[], idx: number) => {
    const target = list[idx];
    if (!target) return;

    flushPlayHistory(false);
    playSessionRef.current = { track: target, maxTimeSec: 0, reported: false };
    preloadedNextKeyRef.current = null;

    setPlaylist(list);
    setCurrentIndex(idx);
    setLyrics([]);
    setCurrentTime(0);
    setDuration(target.duration_ms ? target.duration_ms / 1000 : 0);
    setBuffering(true);

    const audio = audioRef.current;
    if (audio) {
      // 若曲目已下载到本机音乐目录，直接走本地文件 0 流量离线播放；否则走热缓存代理
      const localFilename = downloadedFilenameById.get(target.id);
      audio.src = resolvePlayableAudioUrl(target, localFilename);
      audio.play().catch(() => {
        setBuffering(false);
      });
    }

    try {
      const lr = await api.lyric(target.source, target.source_id);
      if (lr.code === 0 && lr.data) {
        setLyrics(parseLrc(lr.data.lrc, lr.data.tlyric));
      }
    } catch {
      /* 无同步歌词时忽略 */
    }
  };

  const togglePlay = () => {
    const audio = audioRef.current;
    if (!audio || !currentTrack) return;
    if (audio.paused) audio.play().catch(() => {});
    else audio.pause();
  };

  /** 按当前播放模式切歌 */
  const playNext = (delta: number, isAutoEnd = false) => {
    if (!playlist.length) return;
    if (isAutoEnd && playMode === 'single') {
      const audio = audioRef.current;
      if (audio) {
        audio.currentTime = 0;
        if (currentTrack) {
          playSessionRef.current = { track: currentTrack, maxTimeSec: 0, reported: false };
        }
        audio.play().catch(() => {});
      }
      return;
    }
    if (playMode === 'shuffle' && playlist.length > 1) {
      let nextIdx = currentIndex;
      while (nextIdx === currentIndex) {
        nextIdx = Math.floor(Math.random() * playlist.length);
      }
      playTrackList(playlist, nextIdx);
      return;
    }
    const next = (currentIndex + delta + playlist.length) % playlist.length;
    playTrackList(playlist, next);
  };

  /** 循环切换播放模式 */
  const cyclePlayMode = () => {
    setPlayMode((prev) => {
      const next: PlayMode = prev === 'loop' ? 'single' : prev === 'single' ? 'shuffle' : 'loop';
      const label = next === 'loop' ? '列表循环' : next === 'single' ? '单曲循环' : '随机播放';
      showToast(`已切换为：${label}`);
      return next;
    });
  };

  /** 喜欢 / 取消喜欢 */
  const toggleFavorite = async (track: Track) => {
    try {
      if (favIdSet.has(track.id)) {
        await api.removeFavorite(track.id);
        showToast(`已移出我喜欢的音乐：${track.title}`);
      } else {
        await api.addFavorite(track);
        showToast(`已添加到我喜欢的音乐：${track.title}`);
      }
      if (user) {
        await refreshUserPlaylists();
      } else {
        const f = await api.listFavorites();
        if (f.code === 0 && f.data) setFavorites(f.data);
      }
    } catch (err) {
      showToast(err instanceof ApiError ? err.message : '操作失败，请稍后重试');
    }
  };

  /** 打开全站通用的「添加到歌单」轻浮层 */
  const openPlaylistPicker = (e: React.MouseEvent, track: Track) => {
    e.stopPropagation();
    setAccountMenuOpen(false);
    if (!user) {
      showToast('登录后即可将曲目加入个人歌单');
      setAuthOpen(true);
      return;
    }
    setPickerTrack(track);
  };

  /** 确认将曲目写入选中的歌单 */
  const handleAddToPlaylist = async (pl: PlaylistSummary, track: Track) => {
    setPickerTrack(null);
    try {
      await api.playlists.addTrack(pl.id, track);
      await refreshUserPlaylists();
      showToast(`已将《${track.title}》加入歌单《${pl.name}》`);
    } catch (err) {
      showToast(err instanceof ApiError ? err.message : '加入歌单失败');
    }
  };

  /** 左侧导航快捷新建歌单 */
  const handleQuickCreatePlaylist = async (e: React.FormEvent) => {
    e.preventDefault();
    const name = quickPlName.trim();
    if (!name) return;
    try {
      const res = await api.playlists.create({ name });
      setQuickPlName('');
      setQuickCreatingPl(false);
      await refreshUserPlaylists();
      if (res.data) {
        setSelectedPlaylistId(res.data.id);
        setTab('playlists');
      }
      showToast(`已新建歌单《${name}》`);
    } catch (err) {
      showToast(err instanceof ApiError ? err.message : '新建歌单失败');
    }
  };

  /** 安全登出 */
  const handleLogout = async (allDevices = false) => {
    setAccountMenuOpen(false);
    flushPlayHistory(false);
    try {
      await api.auth.logout(allDevices);
    } catch {
      /* 忽略网络异常 */
    }
    setUser(null);
    setPlaylists([]);
    setDevServerUnlocked(false);
    if (tab === 'backend') setTab('discover');
    showToast(allDevices ? '已退出所有设备' : '已退出登录');
  };

  const seekByClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!duration || !audioRef.current) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    audioRef.current.currentTime = ratio * duration;
    setCurrentTime(ratio * duration);
  };

  const volumeByClick = (e: React.MouseEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    const curTimer = sleepTimerRef.current;
    const inFadeWindow =
      curTimer.mode === 'countdown' &&
      !curTimer.finishCurrentTrack &&
      !curTimer.waitingTrackEnd &&
      getRemainingMs(curTimer, Date.now()) <= SLEEP_TIMER_FADE_MS;
    if (inFadeWindow) {
      fadeBypassedRef.current = true;
    }
    volumeRef.current = ratio;
    if (audioRef.current) audioRef.current.volume = ratio;
    setVolume(ratio);
  };

  /** 开启预设或自定义倒计时睡眠定时 */
  const handleStartSleepCountdown = useCallback(
    (minutes: number, saveAsCustom: boolean) => {
      fadeBypassedRef.current = false;
      if (audioRef.current) audioRef.current.volume = volumeRef.current;
      const now = Date.now();
      setSleepNowMs(now);
      updateSleepTimer((prev) =>
        createCountdownState(prev, {
          minutes,
          finishCurrentTrack: prev.preferFinishCurrentTrack,
          saveAsCustom,
          nowMs: now,
        }),
      );
      showToast(`已开启睡眠定时：${minutes} 分钟后暂停`);
    },
    [showToast, updateSleepTimer],
  );

  /** 开启「播完当前歌曲后停止」模式 */
  const handleStartSleepEndOfTrack = useCallback(() => {
    const audio = audioRef.current;
    if (!currentTrackRef.current || !audio || audio.paused) {
      showToast('当前未在播放歌曲');
      return;
    }
    fadeBypassedRef.current = false;
    audio.volume = volumeRef.current;
    updateSleepTimer((prev) => createEndOfTrackState(prev));
    showToast('已开启：播完当前歌曲后自动暂停');
  }, [showToast, updateSleepTimer]);

  /** 切换「到点时等当前歌曲播完再暂停」偏好与运行选项 */
  const handleToggleSleepFinishTrack = useCallback(
    (checked: boolean) => {
      if (checked) {
        fadeBypassedRef.current = false;
        if (audioRef.current) audioRef.current.volume = volumeRef.current;
      }
      updateSleepTimer((prev) => updateFinishTrackOption(prev, checked));
    },
    [updateSleepTimer],
  );

  /** 一键延长睡眠定时 +10 分钟 */
  const handleExtendSleepTimer = useCallback(() => {
    fadeBypassedRef.current = false;
    if (audioRef.current) audioRef.current.volume = volumeRef.current;
    const now = Date.now();
    setSleepNowMs(now);
    updateSleepTimer((prev) => extendSleepTimerState(prev, SLEEP_TIMER_EXTEND_MINUTES, now));
    showToast(`睡眠定时已延长 ${SLEEP_TIMER_EXTEND_MINUTES} 分钟`);
  }, [showToast, updateSleepTimer]);

  /** 取消睡眠定时并立即还原用户设定音量 */
  const handleCancelSleepTimer = useCallback(() => {
    fadeBypassedRef.current = false;
    if (audioRef.current) audioRef.current.volume = volumeRef.current;
    updateSleepTimer((prev) => clearSleepTimerState(prev));
    showToast('已取消睡眠定时');
  }, [showToast, updateSleepTimer]);

  const favoriteTracks: Track[] = useMemo(
    () =>
      favorites.map((f) => ({
        id: f.track_id,
        source: (f.source as MusicSource) || 'netease',
        source_id: f.source_id,
        title: f.title,
        artists: f.artists,
        album: f.album,
        duration_ms: f.duration_ms,
        cover_url: f.cover_url,
        quality: 'high',
        quality_label: f.quality_label,
        ext: f.ext,
      })),
    [favorites],
  );

  // 「我喜欢的音乐」头图拼接封面
  const favCovers = useMemo(() => {
    const set = new Set<string>();
    for (const t of favoriteTracks) {
      if (t.cover_url && (t.cover_url.startsWith('http://') || t.cover_url.startsWith('https://'))) {
        set.add(t.cover_url);
        if (set.size >= 4) break;
      }
    }
    return Array.from(set);
  }, [favoriteTracks]);

  const progressPct = duration > 0 ? Math.min(100, (currentTime / duration) * 100) : 0;
  const userInitial = user ? (user.nickname || user.username).slice(0, 1).toUpperCase() : '';
  const favTotalDur = formatTotalDuration(favoriteTracks);

  /** 一键下载单曲到本机「我的音乐\MusicFree」目录（实时进度同步至左侧「下载管理」） */
  const handleDownloadTrack = useCallback(
    async (track: Track) => {
      if (downloadingIds.has(track.id)) {
        setLyricsOpen(false);
        setDownloadsSubTabHint('active');
        setTab('downloads');
        return;
      }

      // 将任务压入「正在下载」列表顶部（若此前失败重试则原地重置为下载中）
      setDownloadTasks((prev) => [
        {
          track,
          status: 'downloading',
          downloaded: 0,
          total: 0,
          percent: 0,
          speedBps: 0,
        },
        ...prev.filter((t) => t.track.id !== track.id),
      ]);

      try {
        const res = await downloadTrackToLocal(track);
        setDownloadTasks((prev) => prev.filter((t) => t.track.id !== track.id));
        await refreshDownloadedTracks();
        getAudioCacheStats().then((st) => {
          if (st) setCacheStats(st);
        });
        if (res.from_cache) {
          showToast(`已秒速保存到本地：${res.filename}（${formatBytes(res.size_bytes)}）`);
        } else if (res.size_bytes > 0) {
          showToast(`下载完成：${res.filename}（${formatBytes(res.size_bytes)}）`);
        } else {
          showToast(`已开始下载：${res.filename}`);
        }
      } catch (err) {
        const msg = typeof err === 'string' ? err : err instanceof Error ? err.message : '下载失败，请稍后重试';
        setDownloadTasks((prev) =>
          prev.map((t) =>
            t.track.id === track.id
              ? { ...t, status: 'error', speedBps: 0, error: msg }
              : t,
          ),
        );
        showToast(`《${track.title}》下载失败，可在「下载管理」一键重试`);
      }
    },
    [downloadingIds, refreshDownloadedTracks, showToast],
  );

  /** 在资源管理器中定位高亮某首已下载的歌曲文件 */
  const handleRevealDownloadedFile = useCallback(
    async (rec: DownloadedTrackRecord) => {
      try {
        await revealDownloadedFile(rec.saved_path);
      } catch (err) {
        showToast(typeof err === 'string' ? err : '文件不存在或已被移走');
        refreshDownloadedTracks();
      }
    },
    [refreshDownloadedTracks, showToast],
  );

  /** 删除单首本地已下载歌曲并刷新列表 */
  const handleDeleteDownloadedTrack = useCallback(
    async (rec: DownloadedTrackRecord) => {
      try {
        await deleteDownloadedTrack(rec.saved_path, rec.track_id);
        await refreshDownloadedTracks();
        showToast(`已从本地移除：${rec.title}`);
      } catch (err) {
        showToast(typeof err === 'string' ? err : '删除本地文件失败');
      }
    },
    [refreshDownloadedTracks, showToast],
  );

  /** 从「正在下载」列表移除某条失败任务 */
  const handleDismissDownloadTask = useCallback((trackId: string) => {
    setDownloadTasks((prev) => prev.filter((t) => t.track.id !== trackId));
  }, []);

  /** 打开本机歌曲下载目录（%USERPROFILE%\Music\MusicFree） */
  const handleOpenDownloadsFolder = async () => {
    setAccountMenuOpen(false);
    try {
      const dir = await openDownloadsFolder();
      if (dir) showToast(`已打开下载目录：${dir}`);
    } catch (err) {
      showToast(typeof err === 'string' ? err : '无法打开下载目录');
    }
  };

  /** 安全清空播放队列并干净重置音频元素（避免触发空 src 报错） */
  const handleClearQueue = useCallback(() => {
    flushPlayHistory(false);
    playSessionRef.current = null;
    preloadedNextKeyRef.current = null;
    setPlaylist([]);
    setCurrentIndex(-1);
    setLyrics([]);
    setCurrentTime(0);
    setDuration(0);
    setPlaying(false);
    setBuffering(false);
    const audio = audioRef.current;
    if (audio) {
      audio.pause();
      audio.removeAttribute('src');
      audio.load();
    }
    if (shouldStopOnTrackEnd(sleepTimerRef.current)) {
      fadeBypassedRef.current = false;
      updateSleepTimer((prev) => clearSleepTimerState(prev));
      showToast('播放队列已清空，已取消播完当前歌曲后停止');
    }
  }, [flushPlayHistory, showToast, updateSleepTimer]);

  /** 拖拽调整播放队列顺序，精准同步当前播放下标且不中断音频流 */
  const handleReorderQueue = (fromIndex: number, toIndex: number) => {
    if (
      fromIndex === toIndex ||
      fromIndex < 0 ||
      toIndex < 0 ||
      fromIndex >= playlist.length ||
      toIndex >= playlist.length
    ) {
      return;
    }
    const nextList = [...playlist];
    const [moved] = nextList.splice(fromIndex, 1);
    if (!moved) return;
    nextList.splice(toIndex, 0, moved);

    setPlaylist(nextList);
    setCurrentIndex((cur) => {
      if (cur === fromIndex) return toIndex;
      if (fromIndex < cur && toIndex >= cur) return cur - 1;
      if (fromIndex > cur && toIndex <= cur) return cur + 1;
      return cur;
    });
    preloadedNextKeyRef.current = null;
  };

  /** 将指定曲目无打断插队至下一首播放 */
  const handleMoveQueueTrackNext = (index: number) => {
    if (index < 0 || index >= playlist.length) return;
    const targetTrack = playlist[index];
    if (!targetTrack) return;
    if (currentIndex < 0) {
      handleReorderQueue(index, 0);
      showToast(`已移至队首：《${targetTrack.title}》`);
      return;
    }
    if (index === currentIndex || index === currentIndex + 1) return;
    const toIndex = index < currentIndex ? currentIndex : currentIndex + 1;
    handleReorderQueue(index, toIndex);
    showToast(`已设为下一首播放：《${targetTrack.title}》`);
  };

  /** 从播放队列移除单曲（移除当前播放曲目时自动上报历史并顺延衔接下一首） */
  const handleRemoveQueueTrack = (index: number) => {
    if (index < 0 || index >= playlist.length) return;
    const removed = playlist[index];
    const nextList = playlist.filter((_, i) => i !== index);

    if (index !== currentIndex) {
      setPlaylist(nextList);
      if (index < currentIndex) {
        setCurrentIndex((cur) => cur - 1);
      }
      preloadedNextKeyRef.current = null;
      if (removed) {
        showToast(`已从队列移除：《${removed.title}》`);
      }
      return;
    }

    if (nextList.length === 0) {
      handleClearQueue();
      return;
    }

    const nextIdx = Math.min(index, nextList.length - 1);
    const nextTrack = nextList[nextIdx];
    if (playing) {
      playTrackList(nextList, nextIdx);
      return;
    }

    flushPlayHistory(false);
    playSessionRef.current = nextTrack ? { track: nextTrack, maxTimeSec: 0, reported: false } : null;
    preloadedNextKeyRef.current = null;
    setPlaylist(nextList);
    setCurrentIndex(nextIdx);
    setLyrics([]);
    setCurrentTime(0);
    setDuration(nextTrack?.duration_ms ? nextTrack.duration_ms / 1000 : 0);
    setBuffering(false);
    const audio = audioRef.current;
    if (audio && nextTrack) {
      const localFilename = downloadedFilenameById.get(nextTrack.id);
      audio.pause();
      audio.src = resolvePlayableAudioUrl(nextTrack, localFilename);
    }
    if (nextTrack) {
      api
        .lyric(nextTrack.source, nextTrack.source_id)
        .then((lr) => {
          if (lr.code === 0 && lr.data) {
            setLyrics(parseLrc(lr.data.lrc, lr.data.tlyric));
          }
        })
        .catch(() => {
          /* 无同步歌词时忽略 */
        });
    }
  };

  /** 清空本地音频热缓存（保留用户主动下载到音乐目录的歌曲） */
  const handleClearAudioCache = async () => {
    setAccountMenuOpen(false);
    try {
      const freed = await clearAudioCache();
      const st = await getAudioCacheStats();
      if (st) setCacheStats(st);
      showToast(freed > 0 ? `已清理本地音频缓存 ${formatBytes(freed)}` : '当前本地音频缓存已为空');
    } catch {
      showToast('清理缓存失败');
    }
  };

  /** 渲染曲目行右侧的「下载 + 加入歌单 + 喜欢」三操作按钮 */
  const renderTrackActions = (t: Track) => {
    const isFav = favIdSet.has(t.id);
    return (
      <div className="action-cell" onClick={(e) => e.stopPropagation()}>
        <DownloadTrackButton
          track={t}
          downloading={downloadingIds.has(t.id)}
          downloaded={downloadedIds.has(t.id)}
          onDownload={handleDownloadTrack}
        />
        <button className="icon-btn" onClick={(e) => openPlaylistPicker(e, t)} title="加入歌单">
          <Plus size={17} />
        </button>
        <button
          className={`icon-btn ${isFav ? 'faved' : ''}`}
          onClick={() => toggleFavorite(t)}
          title={isFav ? '取消喜欢' : '喜欢'}
        >
          <Heart size={17} fill={isFav ? 'currentColor' : 'none'} />
        </button>
      </div>
    );
  };

  return (
    <div className="desktop-frame">
      <audio
        ref={audioRef}
        onPlay={() => {
          setPlaying(true);
          setBuffering(false);
        }}
        onPlaying={() => setBuffering(false)}
        onWaiting={() => setBuffering(true)}
        onPause={() => setPlaying(false)}
        onTimeUpdate={(e) => {
          const sec = e.currentTarget.currentTime;
          const dur = e.currentTarget.duration || duration;
          setCurrentTime(sec);
          if (playSessionRef.current && sec > playSessionRef.current.maxTimeSec) {
            playSessionRef.current.maxTimeSec = sec;
          }
          // 下一首静默预加载：稳定播放满 10 秒或距本曲结束不足 25 秒时，提前将下一首拉入本地 SSD 缓存
          if (
            currentTrack &&
            playlist.length > 1 &&
            playMode === 'loop' &&
            (sec >= 10 || (dur > 25 && dur - sec <= 25))
          ) {
            const nextTrack = playlist[(currentIndex + 1) % playlist.length];
            if (nextTrack && nextTrack.id !== currentTrack.id) {
              const key = `${currentTrack.id}->${nextTrack.id}`;
              if (preloadedNextKeyRef.current !== key) {
                preloadedNextKeyRef.current = key;
                preloadTrackToLocalCache(nextTrack);
              }
            }
          }
        }}
        onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
        onEnded={() => {
          flushPlayHistory(true);
          if (shouldStopOnTrackEnd(sleepTimerRef.current)) {
            fadeBypassedRef.current = false;
            if (audioRef.current) audioRef.current.volume = volumeRef.current;
            updateSleepTimer((prev) => clearSleepTimerState(prev));
            showToast('当前歌曲已播完，已自动暂停');
            return;
          }
          playNext(1, true);
        }}
        onError={() => {
          setBuffering(false);
          setPlaying(false);
          if (currentTrack) {
            showToast(`《${currentTrack.title}》暂时无法播放，建议切换其他版本`);
          }
        }}
      />

      {toast && (
        <div className="toast">
          <AlertCircle size={15} className="muted-icon" />
          <span>{toast}</span>
        </div>
      )}

      {/* 登录 / 注册弹窗 */}
      <AuthModal
        open={authOpen}
        onClose={() => setAuthOpen(false)}
        onSuccess={(profile, isRegister) => {
          setUser(profile);
          showToast(isRegister ? `欢迎加入 MusicFree，${profile.nickname}` : `欢迎回来，${profile.nickname}`);
        }}
      />

      {/* 新版本检查更新与一键安装弹窗 */}
      <UpdateModal
        open={updateModalOpen}
        currentVersion={appVersion}
        release={availableUpdate}
        onClose={() => setUpdateModalOpen(false)}
        onNotify={showToast}
      />

      {/* 全站通用的「添加到歌单」轻浮层 */}
      {pickerTrack && (
        <div className="modal-backdrop" onClick={() => setPickerTrack(null)}>
          <div className="picker-modal" onClick={(e) => e.stopPropagation()}>
            <div className="picker-head">
              <span className="section-heading">添加到歌单</span>
              <button className="icon-btn" onClick={() => setPickerTrack(null)}>
                <X size={16} />
              </button>
            </div>

            <div className="picker-track-preview">
              <div className="cover-wrap" style={{ width: 42, height: 42 }}>
                {pickerTrack.cover_url ? (
                  <img src={pickerTrack.cover_url} alt="" />
                ) : (
                  <Disc3 size={18} className="muted-icon" />
                )}
              </div>
              <div style={{ minWidth: 0, flex: 1 }}>
                <div className="t-name">{pickerTrack.title}</div>
                <div className="t-sub">{pickerTrack.artists}</div>
              </div>
            </div>

            <div className="picker-list">
              {playlists.length === 0 ? (
                <div className="empty-desc" style={{ padding: '14px 4px', textAlign: 'center' }}>
                  暂无歌单，可先在左侧点击 + 号新建
                </div>
              ) : (
                playlists.map((pl) => (
                  <button
                    key={pl.id}
                    className="picker-item"
                    onClick={() => handleAddToPlaylist(pl, pickerTrack)}
                  >
                    <div className={`pl-icon sm ${pl.is_favorite ? 'fav' : ''}`}>
                      {pl.is_favorite ? <Heart size={14} fill="currentColor" /> : <ListMusic size={14} />}
                    </div>
                    <div style={{ minWidth: 0, flex: 1, textAlign: 'left' }}>
                      <div className="t-name">{pl.name}</div>
                      <div className="t-sub">{pl.track_count} 首歌曲</div>
                    </div>
                  </button>
                ))
              )}
            </div>
          </div>
        </div>
      )}

      {/* ================= 1. 主体双栏（通顶左侧栏 + 纯净护眼主舞台） ================= */}
      <div className="workspace">
        <aside className="rail">
          {/* 左侧通顶品牌区：纯白金属质地 32px 声波徽标 + 19px 干净字标 */}
          <div className="rail-brand" data-tauri-drag-region>
            <div className="brand-emblem" onClick={() => setTab('discover')} title="MusicFree">
              <svg width="32" height="32" viewBox="0 0 32 32" fill="none" aria-hidden="true">
                <rect width="32" height="32" rx="9" fill="#f4f4f6" />
                <rect x="7.5" y="13.5" width="3" height="9" rx="1.5" fill="#111115" />
                <rect x="12.5" y="8.5" width="3" height="15" rx="1.5" fill="#111115" />
                <rect x="17.5" y="11" width="3" height="12.5" rx="1.5" fill="#111115" />
                <rect x="22.5" y="15" width="3" height="7.5" rx="1.5" fill="#111115" />
              </svg>
            </div>
            <span className="brand-wordmark" data-tauri-drag-region>
              MusicFree
            </span>
          </div>

          <div className="rail-scroll">
            {/* 核心探索导航（歌词已升格为底部一键沉浸浮层，不再占用左侧菜单） */}
            <nav className="rail-nav">
              <button
                className={`rail-btn ${tab === 'discover' || tab === 'search' ? 'active' : ''}`}
                onClick={() => {
                  setLyricsOpen(false);
                  setTab('discover');
                }}
              >
                <Compass size={18} strokeWidth={1.9} />
                <span>发现</span>
              </button>
              <button
                className={`rail-btn ${tab === 'ai' ? 'active' : ''}`}
                onClick={() => {
                  setLyricsOpen(false);
                  setTab('ai');
                }}
              >
                <Sparkles size={18} strokeWidth={1.9} />
                <span>AI 推荐</span>
              </button>
            </nav>

            <div className="rail-divider" />

            {/* 我的音乐（唯一「我喜欢的音乐」入口 + 最近播放） */}
            <div className="rail-section-label">我的</div>
            <nav className="rail-nav">
              <button
                className={`rail-btn ${tab === 'favorites' ? 'active' : ''}`}
                onClick={() => {
                  setLyricsOpen(false);
                  setTab('favorites');
                }}
              >
                <Heart
                  size={18}
                  strokeWidth={1.9}
                  className={tab === 'favorites' ? 'rose-icon' : ''}
                  fill={tab === 'favorites' ? 'currentColor' : 'none'}
                />
                <span>我喜欢的音乐</span>
                {favorites.length > 0 && <span className="rail-pill">{favorites.length}</span>}
              </button>
              <button
                className={`rail-btn ${tab === 'history' ? 'active' : ''}`}
                onClick={() => {
                  setLyricsOpen(false);
                  setTab('history');
                }}
              >
                <Clock3 size={18} strokeWidth={1.9} />
                <span>最近播放</span>
              </button>
              <button
                className={`rail-btn ${tab === 'downloads' ? 'active' : ''}`}
                onClick={() => {
                  setLyricsOpen(false);
                  setDownloadsSubTabHint(downloadTasks.length > 0 ? 'active' : 'done');
                  setTab('downloads');
                }}
              >
                <Download size={18} strokeWidth={1.9} />
                <span>下载管理</span>
                {runningDownloads.length > 0 ? (
                  <span className="rail-pill downloading">
                    {runningDownloads.length === 1 && runningDownloads[0].total > 0
                      ? `${runningDownloads[0].percent}%`
                      : `下载 ${runningDownloads.length}`}
                  </span>
                ) : downloadTasks.length > 0 ? (
                  <span className="rail-pill err">{downloadTasks.length}</span>
                ) : downloadedTracks.length > 0 ? (
                  <span className="rail-pill">{downloadedTracks.length}</span>
                ) : null}
              </button>
            </nav>

            <div className="rail-divider" />

            {/* 创建的歌单（仅列出用户自建歌单，彻底消灭重复） */}
            <div className="rail-pl-header">
              <span className="rail-section-label" style={{ padding: 0 }}>
                创建的歌单 {user ? `${customPlaylists.length}` : ''}
              </span>
              <button
                className="rail-add-btn"
                title="新建歌单"
                onClick={() => {
                  if (!user) {
                    setAuthOpen(true);
                    return;
                  }
                  setQuickCreatingPl((v) => !v);
                }}
              >
                <Plus size={14} />
              </button>
            </div>

            {quickCreatingPl && user && (
              <form className="rail-quick-form" onSubmit={handleQuickCreatePlaylist}>
                <input
                  autoFocus
                  value={quickPlName}
                  onChange={(e) => setQuickPlName(e.target.value)}
                  onKeyDown={(e) => e.key === 'Escape' && setQuickCreatingPl(false)}
                  placeholder="输入歌单名后回车..."
                />
              </form>
            )}

            {user ? (
              customPlaylists.length > 0 ? (
                <div className="rail-pl-list">
                  {customPlaylists.map((pl) => {
                    const isActive = tab === 'playlists' && selectedPlaylistId === pl.id;
                    return (
                      <button
                        key={pl.id}
                        className={`rail-pl-item ${isActive ? 'active' : ''}`}
                        onClick={() => {
                          setLyricsOpen(false);
                          setSelectedPlaylistId(pl.id);
                          setTab('playlists');
                        }}
                      >
                        <span className="rail-pl-thumb">
                          <ListMusic size={14} />
                        </span>
                        <span className="rail-pl-name">{pl.name}</span>
                        <span className="rail-pl-cnt mono">{pl.track_count}</span>
                      </button>
                    );
                  })}
                </div>
              ) : (
                <div className="rail-empty-hint">点击右侧 + 创建你的第一个歌单</div>
              )
            ) : (
              <button className="rail-guest-pl" onClick={() => setAuthOpen(true)}>
                <ListMusic size={15} className="muted-icon" />
                <span>登录同步我的歌单</span>
              </button>
            )}
          </div>
        </aside>

        <main className="stage">
          {/* 右侧舒展顶栏（68px 高度：左对齐返回与搜索，右上角头像与窗口控制） */}
          <header className="stage-topbar" data-tauri-drag-region>
            <div className="cmd-search-wrap" data-tauri-drag-region>
              <button
                className={`nav-back-btn ${navHistory.length > 0 || tab !== 'discover' ? 'active' : ''}`}
                disabled={navHistory.length === 0 && tab === 'discover'}
                onClick={navigateBack}
                title="返回上一页"
              >
                <ChevronLeft size={18} />
              </button>

              <div className="cmd-search">
                {searching ? (
                  <Loader2 size={15} className="spin" />
                ) : (
                  <Search size={15} className="muted-icon" />
                )}
                <input
                  ref={searchInputRef}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && doSearch()}
                  placeholder="搜索歌曲、歌手或专辑..."
                />
                {query && (
                  <button
                    className="cmd-clear-btn"
                    onClick={() => {
                      setQuery('');
                      if (tab === 'search') setTab('discover');
                    }}
                    title="清空"
                  >
                    <X size={14} />
                  </button>
                )}
                <span className="kbd-hint">Ctrl K</span>
              </div>
            </div>

            <div className="tb-right">
              <div className="tb-account-wrap" onClick={(e) => e.stopPropagation()}>
                {user ? (
                  <button
                    className={`account-avatar-btn ${accountMenuOpen ? 'open' : ''}`}
                    onClick={() => {
                      setAccountMenuOpen((v) => {
                        const next = !v;
                        if (next) {
                          getAudioCacheStats().then((st) => {
                            if (st) setCacheStats(st);
                          });
                        }
                        return next;
                      });
                    }}
                    title={`${user.nickname} (@${user.username})`}
                  >
                    <span className="avatar-ring">
                      {userInitial}
                      {availableUpdate && <span className="update-dot" />}
                    </span>
                    <span className="account-nick">{user.nickname}</span>
                    <ChevronDown size={14} className="account-chevron" />
                  </button>
                ) : (
                  <button
                    className="account-pill-btn"
                    onClick={() => setAuthOpen(true)}
                    title="登录或注册"
                  >
                    <User size={14} />
                    <span>登录</span>
                  </button>
                )}

                {user && accountMenuOpen && (
                  <div className="account-popover">
                    <div className="ap-header">
                      <div className="avatar-ring lg">{userInitial}</div>
                      <div style={{ minWidth: 0, flex: 1 }}>
                        <div className="ap-name">{user.nickname}</div>
                        <div className="ap-meta">
                          @{user.username} · {user.email}
                        </div>
                      </div>
                    </div>

                    <div className="ap-stats">
                      <button
                        className="ap-stat-cell"
                        onClick={() => {
                          if (customPlaylists.length > 0) {
                            setSelectedPlaylistId(customPlaylists[0].id);
                            setTab('playlists');
                          } else {
                            setTab('favorites');
                          }
                          setAccountMenuOpen(false);
                        }}
                      >
                        <span className="mono ap-stat-num">{customPlaylists.length}</span>
                        <span className="ap-stat-lbl">自建歌单</span>
                      </button>
                      <button
                        className="ap-stat-cell"
                        onClick={() => {
                          setTab('favorites');
                          setAccountMenuOpen(false);
                        }}
                      >
                        <span className="mono ap-stat-num">{favorites.length}</span>
                        <span className="ap-stat-lbl">喜欢歌曲</span>
                      </button>
                    </div>

                    <div className="ap-list">
                      <button
                        className="ap-item"
                        onClick={() => {
                          setTab('history');
                          setAccountMenuOpen(false);
                        }}
                      >
                        <BarChart3 size={15} />
                        <span>听歌统计</span>
                      </button>
                      <button
                        className="ap-item"
                        disabled={checkingUpdate}
                        onClick={() => {
                          setAccountMenuOpen(false);
                          checkAppUpdate(true);
                        }}
                      >
                        {checkingUpdate ? (
                          <Loader2 size={15} className="spin" />
                        ) : availableUpdate ? (
                          <Download size={15} />
                        ) : (
                          <RefreshCw size={15} />
                        )}
                        <span>{availableUpdate ? `升级到 v${availableUpdate.version}` : '检查更新'}</span>
                        <span className="ap-ver-tag mono">v{appVersion}</span>
                      </button>
                      {isTauriRuntime() && (
                        <>
                          <button className="ap-item" onClick={handleOpenDownloadsFolder}>
                            <FolderOpen size={15} />
                            <span>打开下载目录</span>
                          </button>
                          <button className="ap-item" onClick={handleClearAudioCache}>
                            <HardDrive size={15} />
                            <span>清理音频缓存</span>
                            <span className="ap-ver-tag mono">
                              {cacheStats ? formatBytes(cacheStats.total_bytes) : '0 B'}
                            </span>
                          </button>
                        </>
                      )}
                      {canManageServer && (
                        <button
                          className="ap-item"
                          onClick={() => {
                            setServerInput(getServerBaseUrl());
                            setTab('backend');
                            setAccountMenuOpen(false);
                          }}
                        >
                          <Server size={15} />
                          <span>服务与节点设置（管理员）</span>
                        </button>
                      )}
                    </div>

                    <div className="ap-divider" />

                    <div className="ap-list">
                      <button className="ap-item" onClick={() => handleLogout(false)}>
                        <LogOut size={15} />
                        <span>退出当前设备</span>
                      </button>
                      <button className="ap-item danger" onClick={() => handleLogout(true)}>
                        <ShieldOff size={15} />
                        <span>退出全部设备</span>
                      </button>
                    </div>
                  </div>
                )}
              </div>

              <span className="tb-divider" />

              <div className="tb-win-controls">
                {isTauriRuntime() ? (
                  <>
                    <button className="win-btn" onClick={() => winAction('min')} title="最小化">
                      <Minus size={16} />
                    </button>
                    <button className="win-btn" onClick={() => winAction('max')} title="最大化 / 还原">
                      <Maximize2 size={14} />
                    </button>
                    <button className="win-btn close" onClick={() => winAction('close')} title="关闭">
                      <X size={16} />
                    </button>
                  </>
                ) : (
                  <span className="tb-ver">预览</span>
                )}
              </div>
            </div>
          </header>

          <div className={`stage-scroll ${tab === 'ai' ? 'no-pad' : ''}`}>
            {/* 发现页：三层高清唱片画廊 */}
            {tab === 'discover' && (
              <DiscoverView
                data={discoverData}
                loading={discoverLoading}
                currentTrackId={currentTrack?.id}
                playing={playing}
                favIdSet={favIdSet}
                downloadingIds={downloadingIds}
                downloadedIds={downloadedIds}
                onPlayList={playTrackList}
                onExploreTopic={(kw) => doSearch(kw)}
                onOpenArtist={openArtistByName}
                onRefreshHero={handleRefreshHero}
                onRefreshBatch={handleRefreshDiscover}
                onToggleFavorite={toggleFavorite}
                onOpenAddMenu={openPlaylistPicker}
                onDownloadTrack={handleDownloadTrack}
              />
            )}

            {/* 真实歌手主页 */}
            {tab === 'artist' && (
              <ArtistView
                artist={artistDetail}
                loading={artistLoading}
                errorMsg={artistError}
                currentTrackId={currentTrack?.id}
                playing={playing}
                favIdSet={favIdSet}
                downloadingIds={downloadingIds}
                downloadedIds={downloadedIds}
                onPlayList={playTrackList}
                onToggleFavorite={toggleFavorite}
                onOpenAddMenu={openPlaylistPicker}
                onDownloadTrack={handleDownloadTrack}
                onOpenArtist={openArtistByName}
                onNotify={showToast}
              />
            )}

            {/* 独立搜索结果视图（含相关歌手直达卡片） */}
            {tab === 'search' && (
              <div className="search-stage">
                <div className="search-stage-head">
                  <h1 className="page-title">
                    「{activeSearchQuery || query}」
                    <span className="mono search-total">{tracks.length} 首</span>
                  </h1>
                  <div className="filter-strip">
                    {ALL_SOURCES.map((s) => {
                      const active = selectedSources.includes(s.id);
                      const stat = sourceStats.find((st) => st.source === s.id);
                      return (
                        <button
                          key={s.id}
                          className={`src-chip ${active ? 'active' : ''}`}
                          onClick={() => {
                            const next = selectedSources.includes(s.id)
                              ? selectedSources.filter((x) => x !== s.id)
                              : [...selectedSources, s.id];
                            if (next.length === 0) return;
                            setSelectedSources(next);
                            if (activeSearchQuery) doSearch(activeSearchQuery, next);
                          }}
                        >
                          <span>{s.label}</span>
                          {stat && <span className="stat">{stat.count}</span>}
                        </button>
                      );
                    })}
                  </div>
                </div>

                {/* 相关歌手圆形头像直达卡 */}
                {searchArtists.length > 0 && (
                  <div className="search-artists-strip">
                    {searchArtists.map((ar) => (
                      <button
                        key={ar.id}
                        className="artist-hit-card"
                        onClick={() => openArtistById(ar.id)}
                      >
                        <div className="artist-hit-avatar">
                          {ar.avatar_url ? (
                            <img src={ar.avatar_url} alt={ar.name} loading="lazy" />
                          ) : (
                            <Mic2 size={22} className="muted-icon" />
                          )}
                        </div>
                        <div style={{ minWidth: 0, textAlign: 'left' }}>
                          <div className="artist-hit-name">{ar.name}</div>
                          <div className="artist-hit-meta">
                            歌手 · 单曲 {ar.music_count} · 专辑 {ar.album_count}
                          </div>
                        </div>
                      </button>
                    ))}
                  </div>
                )}

                {searching && tracks.length === 0 ? (
                  <div className="empty-stage compact">
                    <Loader2 size={26} className="spin" />
                    <div className="empty-desc">正在搜索曲库...</div>
                  </div>
                ) : tracks.length === 0 ? (
                  <div className="empty-stage compact">
                    <Search size={26} className="muted-icon" />
                    <div className="empty-title">没有找到相关歌曲</div>
                    <div className="empty-desc">换个关键词试试，或勾选其他曲库来源。</div>
                  </div>
                ) : (
                  <div className="track-table">
                    <div className="track-header">
                      <span style={{ textAlign: 'center' }}>#</span>
                      <span>标题</span>
                      <span>专辑</span>
                      <span style={{ textAlign: 'right' }}>操作</span>
                      <span style={{ textAlign: 'right' }}>时长</span>
                    </div>
                    <div className="track-list">
                      {tracks.map((t, i) => {
                        const isCur = currentTrack?.id === t.id;
                        return (
                          <div
                            key={t.id}
                            className={`track-card ${isCur ? 'active' : ''}`}
                            onClick={() => playTrackList(tracks, i)}
                          >
                            <div className="track-idx">
                              {isCur && playing ? (
                                <span className="eq-bars">
                                  <i />
                                  <i />
                                  <i />
                                </span>
                              ) : (
                                String(i + 1).padStart(2, '0')
                              )}
                            </div>

                            <div className="track-title-cell">
                              <div className="cover-wrap">
                                {t.cover_url ? (
                                  <img
                                    src={t.cover_url}
                                    alt=""
                                    onError={(e) => (e.currentTarget.style.display = 'none')}
                                  />
                                ) : (
                                  <Disc3 size={20} className="muted-icon" />
                                )}
                                <div className="cover-play-overlay">
                                  <Play size={16} fill="currentColor" />
                                </div>
                              </div>
                              <div style={{ minWidth: 0 }}>
                                <div className="t-name">{t.title}</div>
                                <div className="t-sub-row">
                                  <span className={qualityInlineClass(t.quality_label)}>{t.quality_label}</span>
                                  <ArtistLinks artists={t.artists} onOpenArtist={openArtistByName} />
                                </div>
                              </div>
                            </div>

                            <div className="t-album">{t.album || '—'}</div>
                            {renderTrackActions(t)}
                            <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* 自建歌单详情页 */}
            {tab === 'playlists' && (
              <PlaylistView
                user={user}
                playlists={customPlaylists}
                selectedPlaylistId={selectedPlaylistId}
                currentTrackId={currentTrack?.id}
                playing={playing}
                downloadingIds={downloadingIds}
                downloadedIds={downloadedIds}
                onSelectPlaylist={setSelectedPlaylistId}
                onRefreshPlaylists={refreshUserPlaylists}
                onPlayList={playTrackList}
                onOpenArtist={openArtistByName}
                onDownloadTrack={handleDownloadTrack}
                onOpenAuth={() => setAuthOpen(true)}
                onNotify={showToast}
              />
            )}

            {/* 唯一的「我喜欢的音乐」页（无边框局部溶底头图 + 纯净暗底列表） */}
            {tab === 'favorites' && (
              <div className="collection-page">
                <section className="collection-hero-clean">
                  {favCovers[0] && (
                    <div
                      className="hero-tint-backdrop"
                      style={{ backgroundImage: `url(${favCovers[0]})` }}
                    />
                  )}
                  <div className="collection-hero-inner">
                    <div className="collection-artwork fav-art">
                      {favCovers.length >= 4 ? (
                        <div className="artwork-collage">
                          {favCovers.map((url) => (
                            <img key={url} src={url} alt="" />
                          ))}
                        </div>
                      ) : favCovers[0] ? (
                        <img src={favCovers[0]} alt="我喜欢的音乐" />
                      ) : (
                        <Heart size={52} fill="currentColor" />
                      )}
                    </div>

                    <div className="collection-meta">
                      <h1 className="collection-title">我喜欢的音乐</h1>
                      <div className="collection-stats">
                        <span className="collection-author">{user ? user.nickname : '本地收藏'}</span>
                        <span className="dot-sep">·</span>
                        <span>{favoriteTracks.length} 首歌曲</span>
                        {favTotalDur && (
                          <>
                            <span className="dot-sep">·</span>
                            <span>{favTotalDur}</span>
                          </>
                        )}
                      </div>
                      <div className="collection-actions">
                        <button
                          className="btn-primary lg"
                          disabled={favoriteTracks.length === 0}
                          onClick={() => playTrackList(favoriteTracks, 0)}
                        >
                          <Play size={16} fill="currentColor" />
                          播放全部
                        </button>
                      </div>
                    </div>
                  </div>
                </section>

                {favoriteTracks.length === 0 ? (
                  <div className="empty-stage compact">
                    <div className="empty-icon">
                      <Heart size={24} />
                    </div>
                    <div className="empty-title">还没有喜欢的歌曲</div>
                    <div className="empty-desc">点击任意歌曲右侧的红心，就会出现在这里。</div>
                  </div>
                ) : (
                  <div className="track-table">
                    <div className="track-header">
                      <span style={{ textAlign: 'center' }}>#</span>
                      <span>标题</span>
                      <span>专辑</span>
                      <span style={{ textAlign: 'right' }}>操作</span>
                      <span style={{ textAlign: 'right' }}>时长</span>
                    </div>
                    <div className="track-list">
                      {favoriteTracks.map((t, i) => {
                        const isCur = currentTrack?.id === t.id;
                        return (
                          <div
                            key={t.id}
                            className={`track-card ${isCur ? 'active' : ''}`}
                            onClick={() => playTrackList(favoriteTracks, i)}
                          >
                            <div className="track-idx">
                              {isCur && playing ? (
                                <span className="eq-bars">
                                  <i />
                                  <i />
                                  <i />
                                </span>
                              ) : (
                                String(i + 1).padStart(2, '0')
                              )}
                            </div>

                            <div className="track-title-cell">
                              <div className="cover-wrap">
                                {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={20} className="muted-icon" />}
                                <div className="cover-play-overlay">
                                  <Play size={16} fill="currentColor" />
                                </div>
                              </div>
                              <div style={{ minWidth: 0 }}>
                                <div className="t-name">{t.title}</div>
                                <div className="t-sub-row">
                                  <span className={qualityInlineClass(t.quality_label)}>{t.quality_label}</span>
                                  <ArtistLinks artists={t.artists} onOpenArtist={openArtistByName} />
                                </div>
                              </div>
                            </div>

                            <div className="t-album">{t.album || '—'}</div>
                            {renderTrackActions(t)}
                            <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            )}

            {tab === 'history' && (
              <HistoryView
                user={user}
                refreshTick={historyRefreshTick}
                downloadingIds={downloadingIds}
                downloadedIds={downloadedIds}
                onPlayList={playTrackList}
                onOpenArtist={openArtistByName}
                onDownloadTrack={handleDownloadTrack}
                onOpenAuth={() => setAuthOpen(true)}
              />
            )}

            {tab === 'downloads' && (
              <DownloadsView
                downloadedTracks={downloadedTracks}
                activeTasks={downloadTasks}
                downloadsDir={cacheStats?.downloads_dir || ''}
                initialSubTab={downloadsSubTabHint}
                currentTrackId={currentTrack?.id}
                playing={playing}
                onPlayList={playTrackList}
                onOpenArtist={openArtistByName}
                onOpenDownloadsFolder={handleOpenDownloadsFolder}
                onRevealFile={handleRevealDownloadedFile}
                onDeleteDownloaded={handleDeleteDownloadedTrack}
                onRetryTask={handleDownloadTrack}
                onDismissTask={handleDismissDownloadTask}
                onRefreshList={refreshDownloadedTracks}
              />
            )}

            {tab === 'ai' && (
              <AiStudioView
                user={user}
                currentTrackId={currentTrack?.id}
                playing={playing}
                favIdSet={favIdSet}
                downloadingIds={downloadingIds}
                downloadedIds={downloadedIds}
                onPlayList={playTrackList}
                onSearchKeyword={(kw) => doSearch(kw)}
                onOpenArtist={openArtistByName}
                onToggleFavorite={toggleFavorite}
                onOpenAddMenu={openPlaylistPicker}
                onDownloadTrack={handleDownloadTrack}
                onRefreshPlaylists={refreshUserPlaylists}
                onOpenAuth={() => setAuthOpen(true)}
                onNotify={showToast}
              />
            )}

            {/* 管理员专属：服务节点切换 + 客户端一键发版中心 */}
            {tab === 'backend' && canManageServer && (
              <div className="admin-stack">
                <div className="panel-card">
                  <div className="panel-title">
                    <Server size={20} />
                    服务与节点设置（管理员专属）
                  </div>
                  <div className="panel-desc">
                    所有客户端默认固定连接云端线上服务（{DEFAULT_SERVER_URL}），仅管理员可在此切换调试节点或恢复默认线上节点。
                  </div>
                  <div style={{ display: 'flex', gap: 10 }}>
                    <input
                      className="field-input"
                      value={serverInput}
                      onChange={(e) => setServerInput(e.target.value)}
                      placeholder={DEFAULT_SERVER_URL}
                    />
                    <button
                      className="btn-primary lg"
                      onClick={() => {
                        setServerBaseUrl(serverInput);
                        setServerInput(getServerBaseUrl());
                        refreshSystem();
                        loadDiscover(discoverBatch, discoverHeroBatch);
                        showToast('已更新服务地址');
                      }}
                    >
                      保存并连接
                    </button>
                  </div>
                  <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap' }}>
                    <button
                      className="btn-soft"
                      onClick={() => {
                        resetServerBaseUrl();
                        setServerInput(DEFAULT_SERVER_URL);
                        refreshSystem();
                        loadDiscover(discoverBatch, discoverHeroBatch);
                        showToast('已恢复默认线上云端节点');
                      }}
                    >
                      恢复默认线上节点
                    </button>
                    <button
                      className="btn-soft"
                      onClick={() => {
                        const localUrl = 'http://127.0.0.1:3080';
                        setServerBaseUrl(localUrl);
                        setServerInput(localUrl);
                        refreshSystem();
                        loadDiscover(discoverBatch, discoverHeroBatch);
                        showToast('已切换至本机开发节点 (127.0.0.1:3080)');
                      }}
                    >
                      切到本机开发节点 (127.0.0.1:3080)
                    </button>
                  </div>
                  <div className="telemetry-box">
                    <div className="pulse-kv">
                      <span>连接状态</span>
                      <b>{health ? '已连接' : '未连接'}</b>
                    </div>
                    <div className="pulse-kv">
                      <span>数据库</span>
                      <b>{health?.db_driver ?? '--'}</b>
                    </div>
                    <div className="pulse-kv">
                      <span>缓存服务</span>
                      <b>{health?.cache_backend ?? '--'}</b>
                    </div>
                    <div className="pulse-kv">
                      <span>已运行</span>
                      <b>{health ? `${health.uptime_secs} 秒` : '--'}</b>
                    </div>
                    <div className="pulse-kv">
                      <span>当前地址</span>
                      <b>{getServerBaseUrl()}</b>
                    </div>
                  </div>
                </div>

                {/* 管理员端内一键发布客户端新版本，推送全员自动弹窗升级 */}
                <form className="panel-card" onSubmit={handlePublishRelease}>
                  <div className="panel-title">
                    <Upload size={20} />
                    发布客户端新版本（全员自动推送更新）
                  </div>
                  <div className="panel-desc">
                    选择新打包的 Windows 安装包（.exe / .msi）上传到云端服务器，所有已安装用户下次打开软件即自动弹出更新提示，一键高速覆盖升级。
                  </div>

                  <div className="telemetry-box">
                    <div className="pulse-kv">
                      <span>本机客户端版本</span>
                      <b>v{appVersion}</b>
                    </div>
                    <div className="pulse-kv">
                      <span>云端最新已发布</span>
                      <b>
                        {cloudLatestRelease
                          ? `v${cloudLatestRelease.version} (${formatBytes(cloudLatestRelease.size_bytes)})`
                          : '暂未发布线上版本'}
                      </b>
                    </div>
                  </div>

                  <div className="auth-row-2">
                    <label className="auth-field">
                      <span>新版本号（如 1.1.0）</span>
                      <div className="auth-input-wrap">
                        <input
                          required
                          value={relVersion}
                          onChange={(e) => setRelVersion(e.target.value)}
                          placeholder="例如 1.1.0"
                        />
                      </div>
                    </label>
                    <label className="auth-field">
                      <span>选择安装包文件（.exe / .msi）</span>
                      <label className="release-file-picker">
                        <Upload size={14} />
                        <span>{relFile ? `${relFile.name} (${formatBytes(relFile.size)})` : '点击选择安装包文件…'}</span>
                        <input
                          type="file"
                          accept=".exe,.msi"
                          style={{ display: 'none' }}
                          onChange={(e) => {
                            const f = e.target.files?.[0] || null;
                            setRelFile(f);
                            // 自动从标准命名（如 MusicFree_1.1.0_x64-setup.exe）预填版本号
                            if (f && !relVersion) {
                              const m = f.name.match(/(\d+\.\d+\.\d+)/);
                              if (m) setRelVersion(m[1]);
                            }
                          }}
                        />
                      </label>
                    </label>
                  </div>

                  <label className="auth-field">
                    <span>更新日志（将直接展示在用户的更新弹窗中）</span>
                    <textarea
                      className="release-notes-input"
                      rows={4}
                      value={relNotes}
                      onChange={(e) => setRelNotes(e.target.value)}
                      placeholder={'1. 新增双语同步歌词与一键译文开关\n2. AI 升级歌词找歌与曲库实查 Agent'}
                    />
                  </label>

                  <div className="auth-options-row">
                    <label className="release-force-check">
                      <input
                        type="checkbox"
                        checked={relForce}
                        onChange={(e) => setRelForce(e.target.checked)}
                      />
                      <span>标记为重要强制更新（用户弹窗不可跳过）</span>
                    </label>

                    <button
                      type="submit"
                      className="btn-primary lg"
                      disabled={relUploading || !isAdmin}
                      title={!isAdmin ? '请先使用管理员账号登录后再发布' : undefined}
                    >
                      {relUploading ? <Loader2 size={15} className="spin" /> : <Upload size={15} />}
                      {relUploading ? '正在上传并校验…' : '上传并推送全员更新'}
                    </button>
                  </div>
                </form>
              </div>
            )}
          </div>

          {/* 独立全舞台沉浸歌词浮层（点左下角封面或底栏「词」弹出，收起无损回到原页） */}
          {lyricsOpen && (
            <section className="lyrics-overlay">
              {currentTrack?.cover_url && (
                <div
                  className="lyrics-overlay-bg"
                  style={{ backgroundImage: `url(${currentTrack.cover_url})` }}
                />
              )}
              <div className="lyrics-overlay-top">
                <button className="btn-soft" onClick={() => setLyricsOpen(false)} title="收起歌词 (Esc)">
                  <ChevronDown size={16} />
                  收起歌词
                </button>
                {hasTranslation && (
                  <button
                    className={`btn-soft lyric-trans-toggle ${showTranslation ? 'active' : ''}`}
                    onClick={() => setShowTranslation((v) => !v)}
                    title={showTranslation ? '隐藏中文翻译' : '显示中文翻译'}
                  >
                    译
                  </button>
                )}
              </div>
              <div className="lyric-theater">
                <div className="vinyl-card">
                  {currentTrack?.cover_url ? (
                    <img className="vinyl-cover" src={currentTrack.cover_url} alt="" />
                  ) : (
                    <div className="vinyl-cover placeholder">
                      <Disc3 size={68} className="muted-icon" />
                    </div>
                  )}
                  <div style={{ textAlign: 'center' }}>
                    <div className="vinyl-title">{currentTrack?.title || '暂未播放'}</div>
                    <div className="vinyl-sub">
                      {currentTrack ? `${currentTrack.artists} · ${currentTrack.quality_label}` : '点播任意歌曲开启同步歌词'}
                    </div>
                  </div>
                </div>
                <div className="lyric-scroll">
                  {lyrics.length === 0 ? (
                    <div className="empty-desc">
                      {currentTrack ? '当前歌曲暂无同步歌词' : '播放任意一首歌，这里会随旋律逐句滚动歌词'}
                    </div>
                  ) : (
                    lyrics.map((l, idx) => (
                      <div
                        key={`${l.time}-${idx}`}
                        ref={idx === activeLyricIdx ? activeLyricRef : null}
                        className={`lyric-item ${idx === activeLyricIdx ? 'active' : ''}`}
                        onClick={() => {
                          if (audioRef.current) {
                            audioRef.current.currentTime = l.time;
                            setCurrentTime(l.time);
                          }
                        }}
                      >
                        <div className="lyric-text">{l.text}</div>
                        {showTranslation && l.trans && <div className="lyric-trans">{l.trans}</div>}
                      </div>
                    ))
                  )}
                </div>
              </div>
            </section>
          )}

          {/* 右侧悬浮曜石毛玻璃播放队列抽屉 */}
          <QueueDrawer
            open={queueOpen}
            playlist={playlist}
            currentIndex={currentIndex}
            playing={playing}
            buffering={buffering}
            playMode={playMode}
            currentTime={currentTime}
            duration={duration}
            favIdSet={favIdSet}
            downloadedIds={downloadedIds}
            quickStartFavoriteCount={favoriteTracks.length}
            canQuickStartDiscover={(discoverData?.quick_picks?.length ?? 0) > 0}
            onClose={() => setQueueOpen(false)}
            onPlayAt={(idx) => playTrackList(playlist, idx)}
            onTogglePlay={togglePlay}
            onCyclePlayMode={cyclePlayMode}
            onMoveToNext={handleMoveQueueTrackNext}
            onReorder={handleReorderQueue}
            onRemoveAt={handleRemoveQueueTrack}
            onClear={handleClearQueue}
            onToggleFavorite={toggleFavorite}
            onOpenAddMenu={openPlaylistPicker}
            onOpenArtist={openArtistByName}
            onQuickPlayFavorites={() => {
              if (favoriteTracks.length > 0) playTrackList(favoriteTracks, 0);
            }}
            onQuickPlayDiscover={() => {
              const picks = discoverData?.quick_picks || [];
              if (picks.length > 0) playTrackList(picks, 0);
            }}
            onExploreDiscover={() => {
              setQueueOpen(false);
              setLyricsOpen(false);
              setTab('discover');
            }}
          />
        </main>
      </div>

      {/* ================= 2. 贴底全宽精密播放控制台 ================= */}
      <footer className="player-bar">
        <div className="dock-left">
          <div
            className="dock-track"
            onClick={() => setLyricsOpen((v) => !v)}
            title={lyricsOpen ? '收起沉浸歌词' : '展开沉浸歌词'}
          >
            <div className="dock-cover">
              {currentTrack?.cover_url ? (
                <img src={currentTrack.cover_url} alt="" />
              ) : (
                <Disc3 size={20} className="muted-icon" />
              )}
            </div>
            <div style={{ minWidth: 0 }}>
              <div className="t-name">{currentTrack?.title || '未在播放'}</div>
              {currentTrack ? (
                <ArtistLinks artists={currentTrack.artists} onOpenArtist={openArtistByName} />
              ) : (
                <div className="t-sub">选择一首歌开始聆听</div>
              )}
            </div>
          </div>

          {currentTrack && (
            <div className="dock-quick-ops">
              <button
                className={`icon-btn ${favIdSet.has(currentTrack.id) ? 'faved' : ''}`}
                onClick={() => toggleFavorite(currentTrack)}
                title={favIdSet.has(currentTrack.id) ? '取消喜欢' : '喜欢'}
              >
                <Heart size={16} fill={favIdSet.has(currentTrack.id) ? 'currentColor' : 'none'} />
              </button>
              <button
                className="icon-btn"
                onClick={(e) => openPlaylistPicker(e, currentTrack)}
                title="加入歌单"
              >
                <Plus size={16} />
              </button>
              <DownloadTrackButton
                track={currentTrack}
                downloading={downloadingIds.has(currentTrack.id)}
                downloaded={downloadedIds.has(currentTrack.id)}
                onDownload={handleDownloadTrack}
                size={16}
              />
            </div>
          )}
        </div>

        <div className="dock-center">
          <div className="dock-controls">
            <button
              className={`icon-btn ${playMode !== 'loop' ? 'active-btn' : ''}`}
              onClick={cyclePlayMode}
              title={playMode === 'loop' ? '列表循环' : playMode === 'single' ? '单曲循环' : '随机播放'}
            >
              {playMode === 'single' ? (
                <Repeat1 size={16} />
              ) : playMode === 'shuffle' ? (
                <Shuffle size={16} />
              ) : (
                <Repeat size={16} />
              )}
            </button>
            <button className="icon-btn" onClick={() => playNext(-1)} title="上一首">
              <SkipBack size={17} />
            </button>
            <button className="dock-play-btn" onClick={togglePlay} title="播放 / 暂停 (Space)">
              {buffering ? (
                <Loader2 size={17} className="spin" />
              ) : playing ? (
                <Pause size={17} fill="currentColor" />
              ) : (
                <Play size={17} fill="currentColor" style={{ marginLeft: 2 }} />
              )}
            </button>
            <button className="icon-btn" onClick={() => playNext(1)} title="下一首">
              <SkipForward size={17} />
            </button>
            <button
              className={`icon-btn lrc-btn ${lyricsOpen ? 'active-btn' : ''}`}
              onClick={() => setLyricsOpen((v) => !v)}
              title={lyricsOpen ? '收起歌词' : '展开歌词'}
            >
              词
            </button>
          </div>

          <div className="scrubber-row">
            <span className="time-label">{formatSec(currentTime)}</span>
            <div className="custom-track" onClick={seekByClick}>
              <div className="custom-rail">
                <div className="custom-fill" style={{ width: `${progressPct}%` }} />
              </div>
              <div className="custom-thumb" style={{ left: `${progressPct}%` }} />
            </div>
            <span className="time-label" style={{ textAlign: 'right' }}>
              {formatSec(duration)}
            </span>
          </div>
        </div>

        <div className="dock-right">
          {currentTrack && (
            <span className={qualityInlineClass(currentTrack.quality_label)}>{currentTrack.quality_label}</span>
          )}
          <SleepTimerControl
            open={sleepTimerOpen}
            state={sleepTimer}
            remainingMs={sleepRemainingMs}
            hasPlayingTrack={Boolean(currentTrack && playing)}
            onToggleOpen={() => {
              setAccountMenuOpen(false);
              setSleepTimerOpen((v) => !v);
            }}
            onClose={() => setSleepTimerOpen(false)}
            onStartCountdown={handleStartSleepCountdown}
            onStartEndOfTrack={handleStartSleepEndOfTrack}
            onToggleFinishCurrentTrack={handleToggleSleepFinishTrack}
            onExtend={handleExtendSleepTimer}
            onCancel={handleCancelSleepTimer}
          />
          <div className="dock-vol">
            <Volume2 size={16} className="muted-icon" />
            <div className="custom-track" style={{ width: 74, minWidth: 48, flex: '0 1 74px' }} onClick={volumeByClick}>
              <div className="custom-rail">
                <div className="custom-fill" style={{ width: `${volume * 100}%` }} />
              </div>
              <div className="custom-thumb" style={{ left: `${volume * 100}%` }} />
            </div>
          </div>
          <button
            className={`queue-toggle-btn ${queueOpen ? 'active' : ''}`}
            onClick={() => setQueueOpen((v) => !v)}
            title="播放队列 (Q)"
          >
            <ListOrdered size={16} />
            {playlist.length > 0 && <span className="mono">{playlist.length}</span>}
          </button>
        </div>
      </footer>
    </div>
  );
}
