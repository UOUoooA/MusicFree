/**
 * =============================================================================
 * MusicFree Desktop 主应用入口组件（App.tsx）
 * 核心职责：
 *   1. 原生无边框 Tauri 2 桌面标题栏 + 右上角头像与悬浮账号面板（仿 Apple Music / 网易云）；
 *   2. 账号体系串联：启动自动恢复登录态、40101 无感刷新、单设备/全设备安全登出；
 *   3. 碳黑母带金（Carbon & Brass）工业声学工作台：发现与检索、我的歌单、我的收藏、
 *      听歌洞察、沉浸剧场、AI 策展室、后端控制台；
 *   4. 高解析音频播放引擎 + 防重精准播放历史埋点上报。
 * =============================================================================
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  AlertCircle,
  ArrowUpRight,
  AudioWaveform,
  BarChart3,
  ChevronDown,
  Disc3,
  Heart,
  ListMusic,
  Loader2,
  LogOut,
  Maximize2,
  Minus,
  Pause,
  Play,
  Plus,
  Search,
  Server,
  ShieldOff,
  SkipBack,
  SkipForward,
  Sparkles,
  User,
  Volume2,
  X,
} from 'lucide-react';
import { AuthModal } from './components/AuthModal';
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
  type FavoriteRecord,
  type HealthStatus,
  type MusicSource,
  type PlaylistSummary,
  type SourceSearchStat,
  type Track,
  type UserProfile,
} from './lib/api';
import { findActiveLyricIndex, formatMs, formatSec, type LyricLine, parseLrc } from './lib/lrc';

/** 左侧主导航标签页联合类型 */
type Tab = 'discover' | 'playlists' | 'favorites' | 'history' | 'lyrics' | 'ai' | 'backend';

/** 后端并发聚合的四大音源定义 */
const ALL_SOURCES: { id: MusicSource; label: string }[] = [
  { id: 'netease', label: '网易云' },
  { id: 'qq', label: 'QQ 音乐' },
  { id: 'kuwo', label: '酷我' },
  { id: 'migu', label: '咪咕' },
];

/** 首页唱片索引精选目录（黑胶厂牌编号风格） */
const CURATED_SCENES = [
  { no: '01', tag: 'FOCUS', title: '深夜声学氛围', desc: '坂本龙一 / 极简钢琴与器乐', kw: '坂本龙一' },
  { no: '02', tag: 'MANDOPOP', title: '孙燕姿无损合集', desc: '网易云 · QQ · 酷我四源解析', kw: '孙燕姿' },
  { no: '03', tag: 'R&B SOUL', title: '陶喆 & 方大同', desc: '高动态 SQ 无损母带听感', kw: '陶喆' },
  { no: '04', tag: 'ELECTRONIC', title: 'Daft Punk 太空声场', desc: '模拟合成器与精密声像定位', kw: 'Daft Punk' },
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
  const [selectedSources, setSelectedSources] = useState<MusicSource[]>(['netease', 'qq', 'kuwo', 'migu']);
  const [tracks, setTracks] = useState<Track[]>([]);
  const [sourceStats, setSourceStats] = useState<SourceSearchStat[]>([]);
  const [searching, setSearching] = useState(false);
  const [lastLatency, setLastLatency] = useState<number | null>(null);
  const [lastCacheHit, setLastCacheHit] = useState(false);

  // 账号、右上角悬浮菜单、歌单、收藏与后端遥测状态
  const [user, setUser] = useState<UserProfile | null>(null);
  const [authOpen, setAuthOpen] = useState(false);
  const [accountMenuOpen, setAccountMenuOpen] = useState(false);
  const [playlists, setPlaylists] = useState<PlaylistSummary[]>([]);
  const [addMenuTrackId, setAddMenuTrackId] = useState<string | null>(null);
  const [historyRefreshTick, setHistoryRefreshTick] = useState(0);
  const [favorites, setFavorites] = useState<FavoriteRecord[]>([]);
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [serverInput, setServerInput] = useState(getServerBaseUrl());
  const [toast, setToast] = useState<string | null>(null);

  // 播放器状态与 DOM 引用
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const activeLyricRef = useRef<HTMLDivElement | null>(null);
  const userRef = useRef<UserProfile | null>(null);
  const authOpenRef = useRef(false);
  const playSessionRef = useRef<PlaySession | null>(null);

  const [playlist, setPlaylist] = useState<Track[]>([]);
  const [currentIndex, setCurrentIndex] = useState(-1);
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
    authOpenRef.current = authOpen;
  }, [authOpen]);

  /** 展示顶部浮层 Toast 提示 */
  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3400);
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

  /** 启动时恢复登录态、注册 Refresh 过期回调，并定时心跳轮询 */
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
    const timer = setInterval(refreshSystem, 15000);
    return () => {
      clearInterval(timer);
      setOnAuthExpired(null);
    };
  }, [refreshSystem, showToast]);

  /** 登录用户变化时，重新同步个人歌单与收藏库 */
  useEffect(() => {
    if (user) {
      refreshUserPlaylists();
    } else {
      setPlaylists([]);
      refreshSystem();
    }
  }, [user, refreshUserPlaylists, refreshSystem]);

  /** 点击页面空白处时自动收起浮层菜单（加入歌单 / 右上角账号卡片） */
  useEffect(() => {
    if (!addMenuTrackId && !accountMenuOpen) return;
    const onGlobalClick = () => {
      setAddMenuTrackId(null);
      setAccountMenuOpen(false);
    };
    window.addEventListener('click', onGlobalClick);
    return () => window.removeEventListener('click', onGlobalClick);
  }, [addMenuTrackId, accountMenuOpen]);

  /** 全局桌面快捷键（Ctrl+K 聚焦搜索框，Space 播放/暂停） */
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      } else if (
        e.code === 'Space' &&
        !authOpenRef.current &&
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

  /**
   * 冲刷并上报当前曲目的播放历史：
   * - 仅在已登录且尚未上报时执行；
   * - 切歌需累计听满 5 秒，完整播放结束需至少 3 秒，避免误点污染流水。
   */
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

  /** 四源异步并发检索 */
  const doSearch = async (kw?: string) => {
    const target = (kw ?? query).trim();
    if (!target || selectedSources.length === 0) return;
    if (kw !== undefined) setQuery(kw);
    setTab('discover');
    setSearching(true);
    try {
      const res = await api.search(target, selectedSources);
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

  const playNext = (delta: number) => {
    if (!playlist.length) return;
    const next = (currentIndex + delta + playlist.length) % playlist.length;
    playTrackList(playlist, next);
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

  /** 将曲目加入指定歌单 */
  const handleAddToPlaylist = async (pl: PlaylistSummary, track: Track) => {
    setAddMenuTrackId(null);
    try {
      await api.playlists.addTrack(pl.id, track);
      await refreshUserPlaylists();
      showToast(`已将《${track.title}》加入歌单《${pl.name}》`);
    } catch (err) {
      showToast(err instanceof ApiError ? `[${err.code}] ${err.message}` : '加入歌单失败');
    }
  };

  /** 触发「+」按钮：未登录引导登录，已登录弹出歌单选择浮层 */
  const openAddMenu = (e: React.MouseEvent, trackId: string) => {
    e.stopPropagation();
    setAccountMenuOpen(false);
    if (!user) {
      showToast('登录后即可将曲目加入个人歌单');
      setAuthOpen(true);
      return;
    }
    setAddMenuTrackId((cur) => (cur === trackId ? null : trackId));
  };

  /** 安全登出（支持仅退出当前设备，或吊销全部设备会话） */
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

  /** 渲染曲目行右侧的「加入歌单 + 收藏」双操作区 */
  const renderTrackActions = (t: Track) => {
    const isFav = favIdSet.has(t.id);
    const isMenuOpen = addMenuTrackId === t.id;
    return (
      <div className="action-cell" onClick={(e) => e.stopPropagation()}>
        <button
          className={`icon-btn ${isMenuOpen ? 'active-btn' : ''}`}
          onClick={(e) => openAddMenu(e, t.id)}
          title="加入歌单"
        >
          <Plus size={15} />
        </button>
        <button
          className={`icon-btn ${isFav ? 'faved' : ''}`}
          onClick={() => toggleFavorite(t)}
          title={isFav ? '取消收藏' : '收藏'}
        >
          <Heart size={15} fill={isFav ? 'currentColor' : 'none'} />
        </button>

        {isMenuOpen && (
          <div className="pl-popover" onClick={(e) => e.stopPropagation()}>
            <div className="pl-popover-title">加入歌单</div>
            {playlists.length === 0 ? (
              <div className="pl-popover-empty">暂无歌单，请先在「我的歌单」中新建</div>
            ) : (
              playlists.map((pl) => (
                <button
                  key={pl.id}
                  className="pl-popover-item"
                  onClick={() => handleAddToPlaylist(pl, t)}
                >
                  {pl.is_favorite ? (
                    <Heart size={13} className="rose-icon" fill="currentColor" />
                  ) : (
                    <ListMusic size={13} className="accent-icon" />
                  )}
                  <span className="pl-popover-name">{pl.name}</span>
                  <span className="mono pl-popover-cnt">{pl.track_count}</span>
                </button>
              ))
            )}
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="desktop-frame">
      {/* 极克制的专辑封面低饱和漫反射环境光（仅在播放歌曲时浮现） */}
      <div className="ambient-layer" />
      <div
        className="ambient-cover-blur"
        style={{
          backgroundImage: currentTrack?.cover_url ? `url(${currentTrack.cover_url})` : 'none',
          opacity: currentTrack?.cover_url ? 0.13 : 0,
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
          playNext(1);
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

      {/* 登录 / 注册认证弹窗（含记住密码） */}
      <AuthModal
        open={authOpen}
        onClose={() => setAuthOpen(false)}
        onSuccess={(profile, isRegister) => {
          setUser(profile);
          showToast(isRegister ? `欢迎加入 MusicFree，${profile.nickname}` : `欢迎回来，${profile.nickname}`);
        }}
      />

      {/* ================= 1. 原生无边框桌面标题栏（含右上角头像菜单） ================= */}
      <header className="titlebar" data-tauri-drag-region>
        <div className="tb-brand" data-tauri-drag-region>
          <div className="tb-logo">
            <AudioWaveform size={13} />
          </div>
          <span className="tb-title">MusicFree</span>
          <span className="tb-ver">MASTER</span>
        </div>

        <div className="cmd-search-wrap" data-tauri-drag-region>
          <div className="cmd-search">
            {searching ? (
              <Loader2 size={13} className="spin accent-icon" />
            ) : (
              <Search size={13} className="muted-icon" />
            )}
            <input
              ref={searchInputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && doSearch()}
              placeholder="检索曲目、歌手、专辑..."
            />
            <span className="kbd-hint">Ctrl K</span>
          </div>
        </div>

        {/* 右上角：头像账号入口 + 1px 金属分隔线 + 原生窗口按钮 */}
        <div className="tb-right">
          <div className="tb-account-wrap" onClick={(e) => e.stopPropagation()}>
            {user ? (
              <button
                className={`account-avatar-btn ${accountMenuOpen ? 'open' : ''}`}
                onClick={() => {
                  setAddMenuTrackId(null);
                  setAccountMenuOpen((v) => !v);
                }}
                title={`${user.nickname} (@${user.username})`}
              >
                <span className="avatar-ring">{userInitial}</span>
                <span className="account-nick">{user.nickname}</span>
                <ChevronDown size={12} className="account-chevron" />
              </button>
            ) : (
              <button
                className="account-pill-btn"
                onClick={() => setAuthOpen(true)}
                title="登录或注册 MusicFree ID"
              >
                <User size={13} />
                <span>登录</span>
              </button>
            )}

            {/* 右上角悬浮个人名片与账号菜单 */}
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
                    <BarChart3 size={14} />
                    <span>30 天听歌洞察</span>
                  </button>
                  <button
                    className="ap-item"
                    onClick={() => {
                      setTab('backend');
                      setAccountMenuOpen(false);
                    }}
                  >
                    <Server size={14} />
                    <span>节点与云同步配置</span>
                  </button>
                </div>

                <div className="ap-divider" />

                <div className="ap-list">
                  <button className="ap-item" onClick={() => handleLogout(false)}>
                    <LogOut size={14} />
                    <span>退出当前设备</span>
                  </button>
                  <button className="ap-item danger" onClick={() => handleLogout(true)}>
                    <ShieldOff size={14} />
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
                  <Minus size={14} />
                </button>
                <button className="win-btn" onClick={() => winAction('max')} title="最大化 / 还原">
                  <Maximize2 size={12} />
                </button>
                <button className="win-btn close" onClick={() => winAction('close')} title="关闭">
                  <X size={14} />
                </button>
              </>
            ) : (
              <span className="tb-ver">WEB</span>
            )}
          </div>
        </div>
      </header>

      {/* ================= 2. 主工作区 ================= */}
      <div className="workspace">
        <aside className="rail">
          <div className="rail-section-label">Library</div>
          <nav className="rail-nav">
            <button className={`rail-btn ${tab === 'discover' ? 'active' : ''}`} onClick={() => setTab('discover')}>
              <Search size={15} />
              发现与检索
            </button>
            <button className={`rail-btn ${tab === 'playlists' ? 'active' : ''}`} onClick={() => setTab('playlists')}>
              <ListMusic size={15} />
              我的歌单
              {user && <span className="rail-pill">{playlists.length}</span>}
            </button>
            <button className={`rail-btn ${tab === 'favorites' ? 'active' : ''}`} onClick={() => setTab('favorites')}>
              <Heart size={15} />
              我的收藏
              <span className="rail-pill">{favorites.length}</span>
            </button>
            <button className={`rail-btn ${tab === 'history' ? 'active' : ''}`} onClick={() => setTab('history')}>
              <BarChart3 size={15} />
              听歌洞察
            </button>
            <button className={`rail-btn ${tab === 'lyrics' ? 'active' : ''}`} onClick={() => setTab('lyrics')}>
              <Disc3 size={15} />
              沉浸剧场
            </button>
          </nav>

          <div className="rail-section-label" style={{ marginTop: 18 }}>
            Studio
          </div>
          <nav className="rail-nav">
            <button className={`rail-btn ${tab === 'ai' ? 'active' : ''}`} onClick={() => setTab('ai')}>
              <Sparkles size={15} />
              AI 策展室
            </button>
            <button className={`rail-btn ${tab === 'backend' ? 'active' : ''}`} onClick={() => setTab('backend')}>
              <Server size={15} />
              后端控制台
            </button>
          </nav>

          {/* 极简底部引擎铭牌（点击直达后端控制台） */}
          <button className="engine-strip" onClick={() => setTab('backend')} title="查看 Rust 后端节点状态">
            <div className="es-top">
              <span className="es-status">
                <span className={`dot-live ${health ? '' : 'off'}`} />
                {health ? 'Rust Core' : 'Engine Offline'}
              </span>
              <Activity size={12} className="muted-icon" />
            </div>
            <div className="es-meta mono">
              {health ? `${health.db_driver} · ${health.cache_backend}` : '127.0.0.1:3080'}
            </div>
          </button>
        </aside>

        <main className="stage">
          <div className="stage-scroll">
            {tab === 'discover' && (
              <>
                <div className="filter-strip">
                  {ALL_SOURCES.map((s) => {
                    const active = selectedSources.includes(s.id);
                    const stat = sourceStats.find((st) => st.source === s.id);
                    return (
                      <button
                        key={s.id}
                        className={`src-chip ${active ? 'active' : ''}`}
                        onClick={() =>
                          setSelectedSources((prev) =>
                            prev.includes(s.id) ? prev.filter((x) => x !== s.id) : [...prev, s.id],
                          )
                        }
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
                      <span>{lastLatency} ms</span>
                      {lastCacheHit && <span className="cache-hit-tag">CACHE</span>}
                    </div>
                  )}
                </div>

                {tracks.length === 0 ? (
                  <div className="editorial-home">
                    <section className="studio-hero">
                      <div className="studio-hero-copy">
                        <div className="eyebrow-tag">MUSICFREE MASTERING CONSOLE · FOUR-SOURCE CONCURRENT</div>
                        <h1 className="hero-h1">声学桌面工作台</h1>
                        <p className="hero-sub">
                          四源全异步竞速无损解析，极低内存原生桌面体验。按 <code className="mono">Ctrl K</code>{' '}
                          即刻检索任意曲目，或从下方唱片索引开始试听。
                        </p>
                      </div>
                      <button className="btn-primary" onClick={() => doSearch('孙燕姿')}>
                        <Play size={14} fill="currentColor" />
                        立刻试听
                      </button>
                    </section>

                    <div className="catalog-head">
                      <span className="eyebrow-tag">CURATED CATALOG</span>
                      <span className="catalog-rule" />
                    </div>

                    <div className="catalog-grid">
                      {CURATED_SCENES.map((sc) => (
                        <button key={sc.kw} className="catalog-card" onClick={() => doSearch(sc.kw)}>
                          <div className="catalog-top">
                            <span className="catalog-no mono">{sc.no}</span>
                            <span className="catalog-tag mono">{sc.tag}</span>
                            <ArrowUpRight size={14} className="catalog-arrow" />
                          </div>
                          <span className="catalog-title">{sc.title}</span>
                          <span className="catalog-desc">{sc.desc}</span>
                        </button>
                      ))}
                    </div>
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
                      <span />
                    </div>
                    <div className="track-list">
                      {tracks.map((t, i) => {
                        const isCur = currentTrack?.id === t.id;
                        const isMenuOpen = addMenuTrackId === t.id;
                        return (
                          <div
                            key={t.id}
                            className={`track-card ${isCur ? 'active' : ''} ${isMenuOpen ? 'menu-open' : ''}`}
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
                                <Disc3 size={17} className="muted-icon" />
                              )}
                              <div className="cover-play-overlay">
                                <Play size={14} fill="currentColor" />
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
              </>
            )}

            {tab === 'playlists' && (
              <PlaylistView
                user={user}
                playlists={playlists}
                currentTrackId={currentTrack?.id}
                onRefreshPlaylists={refreshUserPlaylists}
                onPlayList={playTrackList}
                onOpenAuth={() => setAuthOpen(true)}
                onNotify={showToast}
              />
            )}

            {tab === 'favorites' && (
              <>
                <div className="view-heading-row" style={{ marginBottom: 14 }}>
                  <div>
                    <div className="eyebrow-tag">{user ? 'CLOUD SYNCED FAVORITES' : 'LOCAL FAVORITES'}</div>
                    <h2 className="view-title">我的收藏</h2>
                  </div>
                  {favoriteTracks.length > 0 && (
                    <button className="btn-primary" onClick={() => playTrackList(favoriteTracks, 0)}>
                      <Play size={14} fill="currentColor" />
                      播放全部
                    </button>
                  )}
                </div>

                {favoriteTracks.length === 0 ? (
                  <div className="empty-stage">
                    <div className="empty-icon">
                      <Heart size={22} />
                    </div>
                    <div className="empty-title">收藏曲库为空</div>
                    <div className="empty-desc">点击任意曲目右侧爱心，即可持久保存到你的专属数据库</div>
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
                      <span />
                    </div>
                    <div className="track-list">
                      {favoriteTracks.map((t, i) => {
                        const isCur = currentTrack?.id === t.id;
                        const isMenuOpen = addMenuTrackId === t.id;
                        return (
                          <div
                            key={t.id}
                            className={`track-card ${isCur ? 'active' : ''} ${isMenuOpen ? 'menu-open' : ''}`}
                            onClick={() => playTrackList(favoriteTracks, i)}
                          >
                            <div className="track-idx">{String(i + 1).padStart(2, '0')}</div>
                            <div className="cover-wrap">
                              {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={17} className="muted-icon" />}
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
              </>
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
                <div className="eyebrow-tag">AI SEMANTIC CURATOR</div>
                <div className="panel-title">
                  <Sparkles size={16} className="accent-icon" />
                  AI 语义策展与点歌引擎
                </div>
                <div className="panel-desc">
                  调用后端 <code className="mono">POST /api/v1/ai/recommend</code>。在根目录{' '}
                  <code className="mono">.env</code> 填入 <code className="mono">LLM_BASE_URL</code> 与{' '}
                  <code className="mono">LLM_API_KEY</code> 即可直连大模型。
                </div>
                <div style={{ display: 'flex', gap: 10 }}>
                  <input
                    className="field-input"
                    value={aiPrompt}
                    onChange={(e) => setAiPrompt(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && runAiRecommend()}
                    placeholder="例如：深夜写 Rust 后端，想要冷静极简、克制有质感的纯音乐..."
                  />
                  <button className="btn-primary" onClick={runAiRecommend} disabled={aiLoading}>
                    {aiLoading ? '推理中...' : '生成策展'}
                  </button>
                </div>
                {aiResult && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 10, paddingTop: 6 }}>
                    <div className="panel-desc" style={{ color: 'var(--text)' }}>
                      {aiResult.summary}
                    </div>
                    <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                      {aiResult.keywords.map((kw) => (
                        <button key={kw} className="btn-soft" onClick={() => doSearch(kw)}>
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
                <div className="eyebrow-tag">BACKEND TELEMETRY & ENDPOINT</div>
                <div className="panel-title">
                  <Server size={16} className="accent-icon" />
                  Rust 后端节点与云端切换
                </div>
                <div className="panel-desc">
                  支持本地单机 SQLite 与云服务器 PostgreSQL + Redis 集群地址一键热切换。
                </div>
                <div style={{ display: 'flex', gap: 10 }}>
                  <input
                    className="field-input"
                    value={serverInput}
                    onChange={(e) => setServerInput(e.target.value)}
                    placeholder="http://127.0.0.1:3080"
                  />
                  <button
                    className="btn-primary"
                    onClick={() => {
                      setServerBaseUrl(serverInput);
                      refreshSystem();
                      showToast('已更新后端节点地址');
                    }}
                  >
                    保存并重连
                  </button>
                </div>
                <div className="telemetry-box">
                  <div className="pulse-kv">
                    <span>Service</span>
                    <b>{health?.service ?? 'offline'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>Database Driver</span>
                    <b>{health?.db_driver ?? '--'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>Cache Backend</span>
                    <b>{health?.cache_backend ?? '--'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>Uptime</span>
                    <b>{health ? `${health.uptime_secs}s` : '--'}</b>
                  </div>
                  <div className="pulse-kv">
                    <span>Endpoint</span>
                    <b>{getServerBaseUrl()}</b>
                  </div>
                </div>
              </div>
            )}
          </div>
        </main>
      </div>

      {/* ================= 3. 哑光碳黑悬浮声学播放坞 ================= */}
      <footer className="floating-dock">
        <div className="dock-track" onClick={() => setTab(tab === 'lyrics' ? 'discover' : 'lyrics')}>
          <div className="dock-cover">
            {currentTrack?.cover_url ? (
              <img src={currentTrack.cover_url} alt="" />
            ) : (
              <Disc3 size={19} className="muted-icon" />
            )}
          </div>
          <div style={{ minWidth: 0 }}>
            <div className="t-name" style={{ maxWidth: 195 }}>
              {currentTrack?.title || '等待选择曲目'}
            </div>
            <div className="t-sub" style={{ maxWidth: 195 }}>
              {currentTrack
                ? `${currentTrack.artists} · ${currentTrack.quality_label}`
                : 'MusicFree Mastering Engine'}
            </div>
          </div>
        </div>

        <div className="dock-center">
          <div className="dock-controls">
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
            <button
              className={`icon-btn ${favIdSet.has(currentTrack.id) ? 'faved' : ''}`}
              onClick={() => toggleFavorite(currentTrack)}
              title="收藏"
            >
              <Heart size={16} fill={favIdSet.has(currentTrack.id) ? 'currentColor' : 'none'} />
            </button>
          )}
          <button
            className={`icon-btn ${tab === 'lyrics' ? 'active-btn' : ''}`}
            onClick={() => setTab(tab === 'lyrics' ? 'discover' : 'lyrics')}
            title="沉浸歌词剧场"
          >
            <Disc3 size={16} />
          </button>
          <Volume2 size={15} className="muted-icon" />
          <div className="custom-track" style={{ maxWidth: 94 }} onClick={volumeByClick}>
            <div className="custom-rail">
              <div className="custom-fill" style={{ width: `${volume * 100}%` }} />
            </div>
            <div className="custom-thumb" style={{ left: `${volume * 100}%` }} />
          </div>
        </div>
      </footer>
    </div>
  );
}
