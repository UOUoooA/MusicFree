/**
 * =============================================================================
 * MusicFree Desktop 主应用入口组件（App.tsx）
 * 核心职责：
 *   1. 原生无边框桌面标题栏：左侧品牌、居中搜索框 + `<` 返回发现按钮、右上角头像与悬浮账号面板；
 *   2. 充实的左侧音乐导航栏：主导航 + 分隔线直出「我的歌单 +」一键新建与点选；
 *   3. 发现页与搜索页清晰分离：首页默认呈现三层真实高清唱片画廊，检索时切入四源筛选音频表；
 *   4. 全宽精密 Hi-Fi 底部播放台：支持列表循环/单曲循环/随机播放、音质微标、快捷进歌单与右侧滑出播放队列抽屉；
 *   5. 账号双 Token 无感刷新 + 精准播放历史自动埋点上报。
 * =============================================================================
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  AlertCircle,
  BarChart3,
  ChevronDown,
  ChevronLeft,
  Compass,
  Disc3,
  Heart,
  ListMusic,
  ListOrdered,
  Loader2,
  LogOut,
  Maximize2,
  Minus,
  Pause,
  Play,
  Plus,
  Repeat,
  Repeat1,
  Search,
  Server,
  ShieldOff,
  Shuffle,
  SkipBack,
  SkipForward,
  Sparkles,
  Trash2,
  User,
  Volume2,
  X,
} from 'lucide-react';
import { AuthModal } from './components/AuthModal';
import { DiscoverView } from './components/DiscoverView';
import { HistoryView } from './components/HistoryView';
import { PlaylistView } from './components/PlaylistView';
import {
  api,
  ApiError,
  clearAuthTokens,
  getAccessToken,
  getServerBaseUrl,
  setOnAuthExpired,
  setServerBaseUrl,
  type AiRecommendData,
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

/** 主舞台视图标签联合类型（发现画廊与搜索结果彻底分离） */
type Tab = 'discover' | 'search' | 'playlists' | 'favorites' | 'history' | 'lyrics' | 'ai' | 'backend';

/** 播放器循环与随机模式 */
type PlayMode = 'loop' | 'single' | 'shuffle';

/** 后端并发聚合的四大音源定义 */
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

export default function App() {
  const [tab, setTab] = useState<Tab>('discover');
  const [query, setQuery] = useState('');
  const [activeSearchQuery, setActiveSearchQuery] = useState('');
  const [selectedSources, setSelectedSources] = useState<MusicSource[]>(['netease', 'qq', 'kuwo', 'migu']);
  const [tracks, setTracks] = useState<Track[]>([]);
  const [sourceStats, setSourceStats] = useState<SourceSearchStat[]>([]);
  const [searching, setSearching] = useState(false);
  const [lastLatency, setLastLatency] = useState<number | null>(null);
  const [lastCacheHit, setLastCacheHit] = useState(false);

  // 发现页真实三层唱片画廊数据与「换一批」批次索引
  const [discoverData, setDiscoverData] = useState<DiscoverPayload | null>(null);
  const [discoverBatch, setDiscoverBatch] = useState(0);
  const [discoverLoading, setDiscoverLoading] = useState(false);

  // 账号、右上角悬浮菜单、歌单直出、通用「加入歌单」选择器与后端遥测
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
  const [toast, setToast] = useState<string | null>(null);

  // 播放器状态、播放模式与右侧播放队列抽屉
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const activeLyricRef = useRef<HTMLDivElement | null>(null);
  const userRef = useRef<UserProfile | null>(null);
  const modalBlockingSpaceRef = useRef(false);
  const playSessionRef = useRef<PlaySession | null>(null);

  const [playlist, setPlaylist] = useState<Track[]>([]);
  const [currentIndex, setCurrentIndex] = useState(-1);
  const [playMode, setPlayMode] = useState<PlayMode>('loop');
  const [queueOpen, setQueueOpen] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [buffering, setBuffering] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [volume, setVolume] = useState(0.85);
  const [lyrics, setLyrics] = useState<LyricLine[]>([]);

  // AI 策展状态
  const [aiPrompt, setAiPrompt] = useState('');
  const [aiLoading, setAiLoading] = useState(false);
  const [aiResult, setAiResult] = useState<AiRecommendData | null>(null);

  const currentTrack = currentIndex >= 0 ? playlist[currentIndex] : null;
  const favIdSet = useMemo(() => new Set(favorites.map((f) => f.track_id)), [favorites]);
  const activeLyricIdx = useMemo(() => findActiveLyricIndex(lyrics, currentTime), [lyrics, currentTime]);

  useEffect(() => {
    userRef.current = user;
  }, [user]);

  useEffect(() => {
    modalBlockingSpaceRef.current = authOpen || pickerTrack !== null;
  }, [authOpen, pickerTrack]);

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

  /** 拉取发现页真实高清唱片画廊（命中缓存 <1ms） */
  const loadDiscover = useCallback(async (batch: number) => {
    setDiscoverLoading(true);
    try {
      const res = await api.discover(batch);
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

  /** 启动时恢复登录态、加载发现页三层唱片画廊，并定时心跳轮询 */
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
    loadDiscover(0);
    const timer = setInterval(refreshSystem, 15000);
    return () => {
      clearInterval(timer);
      setOnAuthExpired(null);
    };
  }, [refreshSystem, loadDiscover, showToast]);

  /** 登录用户变化时，重新同步个人歌单与收藏库 */
  useEffect(() => {
    if (user) {
      refreshUserPlaylists();
    } else {
      setPlaylists([]);
      setSelectedPlaylistId(null);
      refreshSystem();
    }
  }, [user, refreshUserPlaylists, refreshSystem]);

  /** 点击页面空白处时自动收起右上角账号菜单 */
  useEffect(() => {
    if (!accountMenuOpen) return;
    const onGlobalClick = () => setAccountMenuOpen(false);
    window.addEventListener('click', onGlobalClick);
    return () => window.removeEventListener('click', onGlobalClick);
  }, [accountMenuOpen]);

  /** 全局桌面快捷键（Ctrl+K 搜索，Space 播放/暂停，Esc 关闭浮层） */
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      } else if (e.key === 'Escape') {
        setPickerTrack(null);
        setQueueOpen(false);
        setAccountMenuOpen(false);
      } else if (
        e.code === 'Space' &&
        !modalBlockingSpaceRef.current &&
        !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)
      ) {
        e.preventDefault();
        const audio = audioRef.current;
        if (audio && audio.src) {
          if (audio.paused) audio.play().catch(() => {});
          else audio.pause();
        }
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  useEffect(() => {
    if (audioRef.current) audioRef.current.volume = volume;
  }, [volume]);

  useEffect(() => {
    if (tab === 'lyrics' && activeLyricRef.current) {
      activeLyricRef.current.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  }, [activeLyricIdx, tab]);

  /** 冲刷并上报当前曲目的播放历史（听满 5 秒或自然播完至少 3 秒） */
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

  /** 四源异步并发检索（自动切入独立的 search 结果视图） */
  const doSearch = async (kw?: string, overrideSources?: MusicSource[]) => {
    const target = (kw ?? query).trim();
    const sourcesToUse = overrideSources ?? selectedSources;
    if (!target || sourcesToUse.length === 0) return;
    if (kw !== undefined) setQuery(kw);
    setActiveSearchQuery(target);
    setTab('search');
    setSearching(true);
    try {
      const res = await api.search(target, sourcesToUse);
      setLastLatency(res.latency_ms);
      setLastCacheHit(res.cache_hit);
      if (res.code === 0 && res.data) {
        setTracks(res.data.tracks);
        setSourceStats(res.data.source_stats);
      }
    } catch (err) {
      if (err instanceof ApiError) {
        showToast(`[${err.code}] ${err.message}`);
      } else {
        showToast('无法连接 Rust 后端，请确认 musicfree-server 已启动');
      }
    } finally {
      setSearching(false);
    }
  };

  /** 发现页「换一批」轮换三组精选唱片墙 */
  const handleRefreshDiscover = () => {
    const nextBatch = discoverData ? (discoverBatch + 1) % 3 : 0;
    setDiscoverBatch(nextBatch);
    loadDiscover(nextBatch);
  };

  /** 切歌并开始播放指定列表的第 idx 首曲目 */
  const playTrackList = async (list: Track[], idx: number) => {
    const target = list[idx];
    if (!target) return;

    flushPlayHistory(false);
    playSessionRef.current = { track: target, maxTimeSec: 0, reported: false };

    setPlaylist(list);
    setCurrentIndex(idx);
    setLyrics([]);
    setCurrentTime(0);
    setDuration(target.duration_ms ? target.duration_ms / 1000 : 0);
    setBuffering(true);

    const audio = audioRef.current;
    if (audio) {
      audio.src = api.playUrl(target.source, target.source_id);
      audio.play().catch(() => {
        setBuffering(false);
      });
    }

    try {
      const lr = await api.lyric(target.source, target.source_id);
      if (lr.code === 0 && lr.data) {
        setLyrics(parseLrc(lr.data.lrc));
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

  /** 遵循当前播放模式（列表循环 / 单曲循环 / 随机播放）切歌 */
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

  /** 收藏 / 取消收藏 */
  const toggleFavorite = async (track: Track) => {
    try {
      if (favIdSet.has(track.id)) {
        await api.removeFavorite(track.id);
        showToast(`已移出收藏：${track.title}`);
      } else {
        await api.addFavorite(track);
        showToast(user ? `已加入「我喜欢的音乐」：${track.title}` : `已收藏至本地库：${track.title}`);
      }
      if (user) {
        await refreshUserPlaylists();
      } else {
        const f = await api.listFavorites();
        if (f.code === 0 && f.data) setFavorites(f.data);
      }
    } catch (err) {
      showToast(err instanceof ApiError ? `[${err.code}] ${err.message}` : '收藏操作失败，请检查后端连接');
    }
  };

  /** 打开全站通用的「选择歌单」轻浮层（支持发现页/搜索页/收藏页/底栏） */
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
      showToast(err instanceof ApiError ? `[${err.code}] ${err.message}` : '加入歌单失败');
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

  /** 安全登出（支持单设备或全部设备吊销） */
  const handleLogout = async (allDevices = false) => {
    setAccountMenuOpen(false);
    flushPlayHistory(false);
    try {
      await api.auth.logout(allDevices);
    } catch {
      /* 即使网络波动也清空本地凭据 */
    }
    setUser(null);
    setPlaylists([]);
    showToast(allDevices ? '已退出所有设备并吊销云端会话' : '已安全退出当前设备');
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
    setVolume(ratio);
  };

  /** 调用 AI 语义策展接口 */
  const runAiRecommend = async () => {
    if (!aiPrompt.trim()) return;
    setAiLoading(true);
    try {
      const res = await api.aiRecommend(aiPrompt);
      if (res.code === 0 && res.data) setAiResult(res.data);
    } catch (err) {
      showToast(err instanceof ApiError ? `[${err.code}] ${err.message}` : 'AI 策展接口暂不可达');
    } finally {
      setAiLoading(false);
    }
  };

  const qualityClass = (label: string) => {
    if (label.includes('母带')) return 'q-pill q-master';
    if (label.includes('Hi-Res')) return 'q-pill q-hires';
    if (label.includes('无损')) return 'q-pill q-lossless';
    return 'q-pill q-high';
  };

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

  const progressPct = duration > 0 ? Math.min(100, (currentTime / duration) * 100) : 0;
  const userInitial = user ? (user.nickname || user.username).slice(0, 1).toUpperCase() : '';

  /** 渲染曲目行右侧的「加入歌单 + 收藏」操作区 */
  const renderTrackActions = (t: Track) => {
    const isFav = favIdSet.has(t.id);
    return (
      <div className="action-cell" onClick={(e) => e.stopPropagation()}>
        <button className="icon-btn" onClick={(e) => openPlaylistPicker(e, t)} title="加入歌单">
          <Plus size={17} />
        </button>
        <button
          className={`icon-btn ${isFav ? 'faved' : ''}`}
          onClick={() => toggleFavorite(t)}
          title={isFav ? '取消收藏' : '收藏'}
        >
          <Heart size={17} fill={isFav ? 'currentColor' : 'none'} />
        </button>
      </div>
    );
  };

  return (
    <div className="desktop-frame">
      {/* 极克制的封面氛围漫反射（仅在播放时以极低饱和映衬空间） */}
      <div className="ambient-layer" />
      <div
        className="ambient-cover-blur"
        style={{
          backgroundImage: currentTrack?.cover_url ? `url(${currentTrack.cover_url})` : 'none',
          opacity: currentTrack?.cover_url ? 0.14 : 0,
        }}
      />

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
          setCurrentTime(sec);
          if (playSessionRef.current && sec > playSessionRef.current.maxTimeSec) {
            playSessionRef.current.maxTimeSec = sec;
          }
        }}
        onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
        onEnded={() => {
          flushPlayHistory(true);
          playNext(1, true);
        }}
        onError={() => {
          setBuffering(false);
          setPlaying(false);
          if (currentTrack) {
            showToast(
              `《${currentTrack.title}》(${currentTrack.source.toUpperCase()}) 暂无可用直链，建议切换其他音源版本`,
            );
          }
        }}
      />

      {toast && (
        <div className="toast">
          <AlertCircle size={14} className="accent-icon" />
          <span>{toast}</span>
        </div>
      )}

      {/* 登录 / 注册弹窗（含记住密码） */}
      <AuthModal
        open={authOpen}
        onClose={() => setAuthOpen(false)}
        onSuccess={(profile, isRegister) => {
          setUser(profile);
          showToast(isRegister ? `欢迎加入 MusicFree，${profile.nickname}` : `欢迎回来，${profile.nickname}`);
        }}
      />

      {/* 全站通用的「添加到歌单」精密选择器弹窗（不惧任何容器裁切） */}
      {pickerTrack && (
        <div className="modal-backdrop" onClick={() => setPickerTrack(null)}>
          <div className="picker-modal" onClick={(e) => e.stopPropagation()}>
            <div className="picker-head">
              <span className="section-heading">添加到歌单</span>
              <button className="icon-btn" onClick={() => setPickerTrack(null)}>
                <X size={15} />
              </button>
            </div>

            <div className="picker-track-preview">
              <div className="cover-wrap" style={{ width: 38, height: 38 }}>
                {pickerTrack.cover_url ? (
                  <img src={pickerTrack.cover_url} alt="" />
                ) : (
                  <Disc3 size={16} className="muted-icon" />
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
                  暂无歌单，可先在左侧栏点击 + 号创建
                </div>
              ) : (
                playlists.map((pl) => (
                  <button
                    key={pl.id}
                    className="picker-item"
                    onClick={() => handleAddToPlaylist(pl, pickerTrack)}
                  >
                    <div className={`pl-icon sm ${pl.is_favorite ? 'fav' : ''}`}>
                      {pl.is_favorite ? <Heart size={13} fill="currentColor" /> : <ListMusic size={13} />}
                    </div>
                    <div style={{ minWidth: 0, flex: 1, textAlign: 'left' }}>
                      <div className="t-name">{pl.name}</div>
                      <div className="t-sub mono">{pl.track_count} 首曲目</div>
                    </div>
                  </button>
                ))
              )}
            </div>
          </div>
        </div>
      )}

      {/* ================= 1. 主体双栏（通顶左侧栏 + 右侧无压抑顶栏与主舞台） ================= */}
      <div className="workspace">
        <aside className="rail">
          {/* 左侧通顶品牌区：定制 32px 暖金声波黑胶 SVG 徽标 + 18px 几何字标 */}
          <div className="rail-brand" data-tauri-drag-region>
            <div className="brand-emblem" onClick={() => setTab('discover')} title="MusicFree">
              <svg width="32" height="32" viewBox="0 0 32 32" fill="none" aria-hidden="true">
                <defs>
                  <linearGradient id="mfGold" x1="2" y1="2" x2="30" y2="30" gradientUnits="userSpaceOnUse">
                    <stop offset="0%" stopColor="#f3c567" />
                    <stop offset="100%" stopColor="#c98b24" />
                  </linearGradient>
                </defs>
                <rect width="32" height="32" rx="9" fill="url(#mfGold)" />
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
            <nav className="rail-nav">
              <button
                className={`rail-btn ${tab === 'discover' || tab === 'search' ? 'active' : ''}`}
                onClick={() => setTab('discover')}
              >
                <Compass size={18} strokeWidth={1.9} />
                <span>发现推荐</span>
              </button>
              <button className={`rail-btn ${tab === 'favorites' ? 'active' : ''}`} onClick={() => setTab('favorites')}>
                <Heart size={18} strokeWidth={1.9} />
                <span>我的收藏</span>
                <span className="rail-pill">{favorites.length}</span>
              </button>
              <button className={`rail-btn ${tab === 'history' ? 'active' : ''}`} onClick={() => setTab('history')}>
                <BarChart3 size={18} strokeWidth={1.9} />
                <span>听歌洞察</span>
              </button>
              <button className={`rail-btn ${tab === 'ai' ? 'active' : ''}`} onClick={() => setTab('ai')}>
                <Sparkles size={18} strokeWidth={1.9} />
                <span>AI 策展室</span>
              </button>
              <button className={`rail-btn ${tab === 'lyrics' ? 'active' : ''}`} onClick={() => setTab('lyrics')}>
                <Disc3 size={18} strokeWidth={1.9} />
                <span>沉浸剧场</span>
              </button>
            </nav>

            <div className="rail-divider" />

            {/* 左侧直出个人歌单资产区 */}
            <div className="rail-pl-header">
              <span className="rail-section-label" style={{ padding: 0 }}>
                创建的歌单 {user ? `${playlists.length}` : ''}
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
              <div className="rail-pl-list">
                {playlists.map((pl) => {
                  const isActive = tab === 'playlists' && selectedPlaylistId === pl.id;
                  return (
                    <button
                      key={pl.id}
                      className={`rail-pl-item ${isActive ? 'active' : ''}`}
                      onClick={() => {
                        setSelectedPlaylistId(pl.id);
                        setTab('playlists');
                      }}
                    >
                      <span className={`rail-pl-thumb ${pl.is_favorite ? 'fav' : ''}`}>
                        {pl.is_favorite ? <Heart size={14} fill="currentColor" /> : <ListMusic size={14} />}
                      </span>
                      <span className="rail-pl-name">{pl.name}</span>
                      <span className="rail-pl-cnt mono">{pl.track_count}</span>
                    </button>
                  );
                })}
              </div>
            ) : (
              <button className="rail-guest-pl" onClick={() => setAuthOpen(true)}>
                <ListMusic size={15} className="accent-icon" />
                <span>登录同步我的歌单</span>
              </button>
            )}
          </div>

          {/* 左下角极简引擎铭牌 */}
          <button
            className={`engine-strip ${tab === 'backend' ? 'active' : ''}`}
            onClick={() => setTab('backend')}
            title="查看本地后端节点与数据库状态"
          >
            <div className="es-top">
              <span className="es-status">
                <span className={`dot-live ${health ? '' : 'off'}`} />
                {health ? '音频引擎在线' : '后端服务离线'}
              </span>
              <Activity size={13} className="muted-icon" />
            </div>
            <div className="es-meta mono">
              {health ? `${health.db_driver} · ${health.cache_backend}` : '127.0.0.1:3080'}
            </div>
          </button>
        </aside>

        <main className="stage">
          {/* 右侧舒展顶栏（64px 高度，无生硬切割线：左对齐返回与搜索，右侧头像与原生窗口控制） */}
          <header className="stage-topbar" data-tauri-drag-region>
            <div className="cmd-search-wrap" data-tauri-drag-region>
              <button
                className={`nav-back-btn ${tab !== 'discover' ? 'active' : ''}`}
                disabled={tab === 'discover'}
                onClick={() => setTab('discover')}
                title="返回发现推荐"
              >
                <ChevronLeft size={17} />
              </button>

              <div className="cmd-search">
                {searching ? (
                  <Loader2 size={15} className="spin accent-icon" />
                ) : (
                  <Search size={15} className="muted-icon" />
                )}
                <input
                  ref={searchInputRef}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && doSearch()}
                  placeholder="搜索曲目、歌手、专辑..."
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
                    onClick={() => setAccountMenuOpen((v) => !v)}
                    title={`${user.nickname} (@${user.username})`}
                  >
                    <span className="avatar-ring">{userInitial}</span>
                    <span className="account-nick">{user.nickname}</span>
                    <ChevronDown size={14} className="account-chevron" />
                  </button>
                ) : (
                  <button
                    className="account-pill-btn"
                    onClick={() => setAuthOpen(true)}
                    title="登录或注册 MusicFree ID"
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
                          setTab('playlists');
                          setAccountMenuOpen(false);
                        }}
                      >
                        <span className="mono ap-stat-num">{playlists.length}</span>
                        <span className="ap-stat-lbl">歌单</span>
                      </button>
                      <button
                        className="ap-stat-cell"
                        onClick={() => {
                          setTab('favorites');
                          setAccountMenuOpen(false);
                        }}
                      >
                        <span className="mono ap-stat-num">{favorites.length}</span>
                        <span className="ap-stat-lbl">收藏</span>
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
                        <span>30 天听歌洞察</span>
                      </button>
                      <button
                        className="ap-item"
                        onClick={() => {
                          setTab('backend');
                          setAccountMenuOpen(false);
                        }}
                      >
                        <Server size={15} />
                        <span>节点与云同步配置</span>
                      </button>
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
                  <span className="tb-ver">WEB</span>
                )}
              </div>
            </div>
          </header>

          <div className="stage-scroll">
            {/* 发现页：三层真实高清唱片画廊 */}
            {tab === 'discover' && (
              <DiscoverView
                data={discoverData}
                loading={discoverLoading}
                currentTrackId={currentTrack?.id}
                playing={playing}
                favIdSet={favIdSet}
                onPlayList={playTrackList}
                onExploreTopic={(kw) => doSearch(kw)}
                onRefreshBatch={handleRefreshDiscover}
                onToggleFavorite={toggleFavorite}
                onOpenAddMenu={openPlaylistPicker}
              />
            )}

            {/* 独立搜索结果视图：这里才展示四源筛选芯片与耗时指标 */}
            {tab === 'search' && (
              <div className="search-stage">
                <div className="search-stage-head">
                  <div>
                    <h1 className="page-title">
                      「{activeSearchQuery || query}」
                      <span className="mono search-total">共 {tracks.length} 首</span>
                    </h1>
                    <div className="page-subtitle">四源并发无损检索结果，可按音源自由筛选</div>
                  </div>
                  <button className="btn-soft lg" onClick={() => setTab('discover')}>
                    <ChevronLeft size={15} />
                    返回发现推荐
                  </button>
                </div>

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
                        {stat && (
                          <span className="stat">
                            {stat.count} · {stat.latency_ms}ms
                          </span>
                        )}
                      </button>
                    );
                  })}
                  {lastLatency !== null && (
                    <div className="latency-pill">
                      <span>耗时 {lastLatency} ms</span>
                      {lastCacheHit && <span className="cache-hit-tag">命中缓存</span>}
                    </div>
                  )}
                </div>

                {searching && tracks.length === 0 ? (
                  <div className="empty-stage compact">
                    <Loader2 size={26} className="spin accent-icon" />
                    <div className="empty-desc">正在并发检索四大音源高解析曲库...</div>
                  </div>
                ) : tracks.length === 0 ? (
                  <div className="empty-stage compact">
                    <Search size={26} className="muted-icon" />
                    <div className="empty-title">未找到匹配曲目</div>
                    <div className="empty-desc">尝试换个关键词或勾选更多音乐源</div>
                  </div>
                ) : (
                  <div className="track-table">
                    <div className="track-header">
                      <span style={{ textAlign: 'center' }}>#</span>
                      <span />
                      <span>曲目</span>
                      <span>专辑</span>
                      <span>音质</span>
                      <span>音源</span>
                      <span>时长</span>
                      <span style={{ textAlign: 'right' }}>操作</span>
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
                              <div className="t-sub">{t.artists}</div>
                            </div>
                            <div className="t-album">{t.album || '—'}</div>
                            <div>
                              <span className={qualityClass(t.quality_label)}>{t.quality_label}</span>
                            </div>
                            <div className="src-tag">{t.source.toUpperCase()}</div>
                            <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                            {renderTrackActions(t)}
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            )}

            {tab === 'playlists' && (
              <PlaylistView
                user={user}
                playlists={playlists}
                selectedPlaylistId={selectedPlaylistId}
                currentTrackId={currentTrack?.id}
                onSelectPlaylist={setSelectedPlaylistId}
                onRefreshPlaylists={refreshUserPlaylists}
                onPlayList={playTrackList}
                onOpenAuth={() => setAuthOpen(true)}
                onNotify={showToast}
              />
            )}

            {tab === 'favorites' && (
              <div className="collection-page">
                <section className="collection-hero">
                  <div className="collection-artwork fav-art">
                    {favoriteTracks[0]?.cover_url ? (
                      <img src={favoriteTracks[0].cover_url} alt="我的收藏" />
                    ) : (
                      <Heart size={52} fill="currentColor" />
                    )}
                  </div>

                  <div className="collection-meta">
                    <div className="collection-kind">
                      <span>{user ? '云端同步收藏' : '本地收藏曲库'}</span>
                    </div>
                    <h1 className="collection-title">我的收藏</h1>
                    <p className="collection-desc">
                      {user
                        ? '已与你的账号默认「我喜欢的音乐」实时同步，跨设备畅听无损曲目。'
                        : '当前以游客模式保存在本机数据库，登录后可开启多端同步与个人歌单管理。'}
                    </p>
                    <div className="collection-stats">
                      <span>{user ? user.nickname : '本地听众'}</span>
                      <span className="dot-sep">·</span>
                      <span>共 {favoriteTracks.length} 首歌曲</span>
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
                </section>

                {favoriteTracks.length === 0 ? (
                  <div className="empty-stage compact">
                    <div className="empty-icon">
                      <Heart size={24} />
                    </div>
                    <div className="empty-title">收藏曲库还是空的</div>
                    <div className="empty-desc">点击任意曲目右侧爱心，即可持久保存到你的专属曲库。</div>
                  </div>
                ) : (
                  <div className="track-table">
                    <div className="track-header">
                      <span style={{ textAlign: 'center' }}>#</span>
                      <span />
                      <span>曲目</span>
                      <span>专辑</span>
                      <span>音质</span>
                      <span>音源</span>
                      <span>时长</span>
                      <span style={{ textAlign: 'right' }}>操作</span>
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
                            <div className="track-idx">{String(i + 1).padStart(2, '0')}</div>
                            <div className="cover-wrap">
                              {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={20} className="muted-icon" />}
                              <div className="cover-play-overlay">
                                <Play size={16} fill="currentColor" />
                              </div>
                            </div>
                            <div style={{ minWidth: 0 }}>
                              <div className="t-name">{t.title}</div>
                              <div className="t-sub">{t.artists}</div>
                            </div>
                            <div className="t-album">{t.album || '—'}</div>
                            <div>
                              <span className={qualityClass(t.quality_label)}>{t.quality_label}</span>
                            </div>
                            <div className="src-tag">{t.source.toUpperCase()}</div>
                            <div className="mono track-time">{formatMs(t.duration_ms)}</div>
                            {renderTrackActions(t)}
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
                onPlayList={playTrackList}
                onOpenAuth={() => setAuthOpen(true)}
              />
            )}

            {tab === 'lyrics' && (
              <div className="lyric-theater">
                <div className="vinyl-card">
                  {currentTrack?.cover_url ? (
                    <img className="vinyl-cover" src={currentTrack.cover_url} alt="" />
                  ) : (
                    <div className="vinyl-cover placeholder">
                      <Disc3 size={64} className="muted-icon" />
                    </div>
                  )}
                  <div style={{ textAlign: 'center' }}>
                    <div className="vinyl-title">{currentTrack?.title || '未在播放'}</div>
                    <div className="vinyl-sub">
                      {currentTrack ? `${currentTrack.artists} · ${currentTrack.quality_label}` : '点播任意曲目开启沉浸歌词'}
                    </div>
                  </div>
                </div>
                <div className="lyric-scroll">
                  {lyrics.length === 0 ? (
                    <div className="empty-desc">暂无同步歌词</div>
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
                        {l.text}
                      </div>
                    ))
                  )}
                </div>
              </div>
            )}

            {tab === 'ai' && (
              <div className="panel-card">
                <div className="panel-title">
                  <Sparkles size={19} className="accent-icon" />
                  AI 语义策展与点歌引擎
                </div>
                <div className="panel-desc">
                  输入当下的心情、场景或音乐风格，由后端智能解析推荐关键词并一键拉起无损检索。
                </div>
                <div style={{ display: 'flex', gap: 10 }}>
                  <input
                    className="field-input"
                    value={aiPrompt}
                    onChange={(e) => setAiPrompt(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && runAiRecommend()}
                    placeholder="例如：深夜写代码，想要冷静极简、克制有质感的纯音乐..."
                  />
                  <button className="btn-primary lg" onClick={runAiRecommend} disabled={aiLoading}>
                    {aiLoading ? '推理中...' : '生成策展'}
                  </button>
                </div>
                {aiResult && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 12, paddingTop: 6 }}>
                    <div className="panel-desc" style={{ color: 'var(--text)' }}>
                      {aiResult.summary}
                    </div>
                    <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                      {aiResult.keywords.map((kw) => (
                        <button key={kw} className="btn-soft lg" onClick={() => doSearch(kw)}>
                          检索「{kw}」
                        </button>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            )}

            {tab === 'backend' && (
              <div className="panel-card">
                <div className="panel-title">
                  <Server size={19} className="accent-icon" />
                  后端节点与云端切换
                </div>
                <div className="panel-desc">
                  支持本地单机数据库与云服务器集群地址一键热切换，切换后立即生效。
                </div>
                <div style={{ display: 'flex', gap: 10 }}>
                  <input
                    className="field-input"
                    value={serverInput}
                    onChange={(e) => setServerInput(e.target.value)}
                    placeholder="http://127.0.0.1:3080"
                  />
                  <button
                    className="btn-primary lg"
                    onClick={() => {
                      setServerBaseUrl(serverInput);
                      refreshSystem();
                      loadDiscover(discoverBatch);
                      showToast('已更新后端节点地址');
                    }}
                  >
                    保存并重连
                  </button>
                </div>
                <div className="telemetry-box">
                  <div className="pulse-kv">
                    <span>服务状态</span>
                    <b>{health ? `${health.service}（运行中）` : '未连接'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>数据库引擎</span>
                    <b>{health?.db_driver ?? '--'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>缓存服务</span>
                    <b>{health?.cache_backend ?? '--'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>持续运行时间</span>
                    <b>{health ? `${health.uptime_secs} 秒` : '--'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>当前连接地址</span>
                    <b>{getServerBaseUrl()}</b>
                  </div>
                </div>
              </div>
            )}
          </div>

          {/* 右侧滑出：当前播放队列抽屉 */}
          {queueOpen && (
            <aside className="queue-drawer">
              <div className="qd-head">
                <div>
                  <div className="section-heading">
                    当前播放队列 <span className="mono muted-count">{playlist.length}</span>
                  </div>
                </div>
                <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                  {playlist.length > 0 && (
                    <button
                      className="icon-btn"
                      title="清空播放队列"
                      onClick={() => {
                        setPlaylist([]);
                        setCurrentIndex(-1);
                        if (audioRef.current) {
                          audioRef.current.pause();
                          audioRef.current.src = '';
                        }
                        setPlaying(false);
                      }}
                    >
                      <Trash2 size={14} />
                    </button>
                  )}
                  <button className="icon-btn" onClick={() => setQueueOpen(false)} title="关闭">
                    <X size={15} />
                  </button>
                </div>
              </div>

              <div className="qd-list">
                {playlist.length === 0 ? (
                  <div className="empty-desc" style={{ padding: '40px 14px', textAlign: 'center' }}>
                    播放队列为空，去发现画廊点播一首吧
                  </div>
                ) : (
                  playlist.map((t, i) => {
                    const isCur = i === currentIndex;
                    return (
                      <div
                        key={`${t.id}-${i}`}
                        className={`qd-item ${isCur ? 'active' : ''}`}
                        onClick={() => playTrackList(playlist, i)}
                      >
                        <div className="qd-idx">
                          {isCur && playing ? (
                            <span className="eq-bars">
                              <i />
                              <i />
                              <i />
                            </span>
                          ) : (
                            <span className="mono">{String(i + 1).padStart(2, '0')}</span>
                          )}
                        </div>
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <div className="t-name">{t.title}</div>
                          <div className="t-sub">{t.artists}</div>
                        </div>
                        <span className="mono qd-time">{formatMs(t.duration_ms)}</span>
                      </div>
                    );
                  })
                )}
              </div>
            </aside>
          )}
        </main>
      </div>

      {/* ================= 3. 贴底全宽精密 Hi-Fi 播放控制台 ================= */}
      <footer className="player-bar">
        {/* 左侧：高清封面 + 曲目信息 + 快捷收藏与加入歌单 */}
        <div className="dock-left">
          <div className="dock-track" onClick={() => setTab(tab === 'lyrics' ? 'discover' : 'lyrics')}>
            <div className="dock-cover">
              {currentTrack?.cover_url ? (
                <img src={currentTrack.cover_url} alt="" />
              ) : (
                <Disc3 size={20} className="muted-icon" />
              )}
            </div>
            <div style={{ minWidth: 0 }}>
              <div className="t-name">{currentTrack?.title || '等待选择曲目'}</div>
              <div className="t-sub">
                {currentTrack ? currentTrack.artists : '无损音频引擎已就绪'}
              </div>
            </div>
          </div>

          {currentTrack && (
            <div className="dock-quick-ops">
              <button
                className={`icon-btn ${favIdSet.has(currentTrack.id) ? 'faved' : ''}`}
                onClick={() => toggleFavorite(currentTrack)}
                title={favIdSet.has(currentTrack.id) ? '取消收藏' : '收藏'}
              >
                <Heart size={15} fill={favIdSet.has(currentTrack.id) ? 'currentColor' : 'none'} />
              </button>
              <button
                className="icon-btn"
                onClick={(e) => openPlaylistPicker(e, currentTrack)}
                title="加入歌单"
              >
                <Plus size={15} />
              </button>
            </div>
          )}
        </div>

        {/* 中间：播放模式 + 切歌控制 + 歌词开关 + 宽幅声学进度条 */}
        <div className="dock-center">
          <div className="dock-controls">
            <button
              className={`icon-btn ${playMode !== 'loop' ? 'active-btn' : ''}`}
              onClick={cyclePlayMode}
              title={playMode === 'loop' ? '列表循环' : playMode === 'single' ? '单曲循环' : '随机播放'}
            >
              {playMode === 'single' ? (
                <Repeat1 size={15} />
              ) : playMode === 'shuffle' ? (
                <Shuffle size={15} />
              ) : (
                <Repeat size={15} />
              )}
            </button>
            <button className="icon-btn" onClick={() => playNext(-1)} title="上一首">
              <SkipBack size={16} />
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
              <SkipForward size={16} />
            </button>
            <button
              className={`icon-btn lrc-btn ${tab === 'lyrics' ? 'active-btn' : ''}`}
              onClick={() => setTab(tab === 'lyrics' ? 'discover' : 'lyrics')}
              title="沉浸歌词剧场"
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

        {/* 右侧：真实音质徽章 + 音量调节 + 播放队列抽屉按钮 */}
        <div className="dock-right">
          {currentTrack && (
            <span className={qualityClass(currentTrack.quality_label)}>{currentTrack.quality_label}</span>
          )}
          <div className="dock-vol">
            <Volume2 size={15} className="muted-icon" />
            <div className="custom-track" style={{ width: 88 }} onClick={volumeByClick}>
              <div className="custom-rail">
                <div className="custom-fill" style={{ width: `${volume * 100}%` }} />
              </div>
              <div className="custom-thumb" style={{ left: `${volume * 100}%` }} />
            </div>
          </div>
          <button
            className={`queue-toggle-btn ${queueOpen ? 'active' : ''}`}
            onClick={() => setQueueOpen((v) => !v)}
            title="展开播放队列"
          >
            <ListOrdered size={15} />
            {playlist.length > 0 && <span className="mono">{playlist.length}</span>}
          </button>
        </div>
      </footer>
    </div>
  );
}
