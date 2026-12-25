/**
 * =============================================================================
 * MusicFree Desktop 主应用入口组件（App.tsx）
 * 核心职责：
 *   1. 原生无边框 Tauri 2 桌面标题栏与全局快捷检索（Ctrl+K / Space）；
 *   2. 账号体系串联：启动自动恢复登录态、40101 无感刷新失败回调、用户身份胶囊与安全登出；
 *   3. 多视图工作台：发现与检索、我的歌单、我的收藏、听歌洞察、沉浸剧场、AI 策展室、后端控制台；
 *   4. 高解析音频播放引擎 + 自动播放历史埋点上报（切歌或播完满 5 秒自动写入 play_histories）。
 * =============================================================================
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  AlertCircle,
  AudioWaveform,
  BarChart3,
  Disc3,
  Heart,
  ListMusic,
  Loader2,
  LogIn,
  LogOut,
  Maximize2,
  Minus,
  Pause,
  Play,
  Plus,
  Search,
  Server,
  SkipBack,
  SkipForward,
  Sparkles,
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

/** 首页 Bento 推荐场景卡片 */
const CURATED_SCENES = [
  { tag: 'FOCUS · 专注编码', title: '深夜声学氛围', desc: '坂本龙一 / Lo-Fi / 极简电子', kw: '坂本龙一' },
  { tag: 'MANDOPOP · 华语经典', title: '孙燕姿无损合集', desc: '网易云 / QQ / 酷我四源并发', kw: '孙燕姿' },
  { tag: 'R&B · 灵魂律动', title: '陶喆 & 方大同', desc: '高解析 SQ 无损直连解析', kw: '陶喆' },
  { tag: 'ELECTRONIC · 科技感', title: 'Daft Punk 太空声场', desc: '合成器与高动态音频体验', kw: 'Daft Punk' },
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

  // 账号、歌单、收藏与后端遥测状态
  const [user, setUser] = useState<UserProfile | null>(null);
  const [authOpen, setAuthOpen] = useState(false);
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
      showToast('登录会话已过期，请重新登录');
    });

    if (getAccessToken()) {
      api.auth
        .me()
        .then((res) => {
          if (res.data) {
            setUser(res.data);
          }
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

  /** 点击空白区域时自动收起「加入歌单」悬浮菜单 */
  useEffect(() => {
    if (!addMenuTrackId) return;
    const onGlobalClick = () => setAddMenuTrackId(null);
    window.addEventListener('click', onGlobalClick);
    return () => window.removeEventListener('click', onGlobalClick);
  }, [addMenuTrackId]);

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
   * - 切歌需累计听满 5 秒，完整播放结束需至少 3 秒，防止误触点播产生垃圾流水。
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

    // 切歌前先结算上一首曲目的真实听歌时长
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

  /** 收藏 / 取消收藏（登录态写入用户默认「我喜欢的音乐」，游客写入本地收藏表） */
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

  /** 将曲目加入用户指定的某个自建/默认歌单 */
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
    if (!user) {
      showToast('登录后即可将曲目加入个人歌单');
      setAuthOpen(true);
      return;
    }
    setAddMenuTrackId((cur) => (cur === trackId ? null : trackId));
  };

  /** 安全登出当前账号并吊销服务端会话 */
  const handleLogout = async () => {
    flushPlayHistory(false);
    try {
      await api.auth.logout(false);
    } catch {
      /* 即使网络波动也清空本地凭据 */
    }
    setUser(null);
    setPlaylists([]);
    showToast('已安全退出登录');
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
                    <Heart size={13} color="#fb7185" fill="#fb7185" />
                  ) : (
                    <ListMusic size={13} color="#60a5fa" />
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
      <div className="ambient-layer" />
      <div
        className="ambient-cover-blur"
        style={{
          backgroundImage: currentTrack?.cover_url ? `url(${currentTrack.cover_url})` : 'none',
          opacity: currentTrack?.cover_url ? 0.2 : 0,
        }}
      />
      <div className="grid-noise" />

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
          <AlertCircle size={15} color="#60a5fa" />
          <span>{toast}</span>
        </div>
      )}

      {/* 登录 / 注册认证弹窗 */}
      <AuthModal
        open={authOpen}
        onClose={() => setAuthOpen(false)}
        onSuccess={(profile, isRegister) => {
          setUser(profile);
          showToast(isRegister ? `欢迎加入 MusicFree，${profile.nickname}！` : `欢迎回来，${profile.nickname}`);
        }}
      />

      {/* ================= 1. 原生无边框桌面标题栏 ================= */}
      <header className="titlebar" data-tauri-drag-region>
        <div className="tb-brand" data-tauri-drag-region>
          <div className="tb-logo">
            <AudioWaveform size={13} />
          </div>
          <span className="tb-title">MusicFree</span>
          <span className="tb-ver">STUDIO</span>
        </div>

        <div className="cmd-search-wrap" data-tauri-drag-region>
          <div className="cmd-search">
            {searching ? <Loader2 size={13} className="spin" color="#60a5fa" /> : <Search size={13} color="#64748b" />}
            <input
              ref={searchInputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && doSearch()}
              placeholder="检索曲目、歌手、专辑（四源并发无损解析）..."
            />
            <span className="kbd-hint">Ctrl K</span>
          </div>
        </div>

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
            <span className="tb-ver" style={{ color: '#94a3b8', borderColor: 'rgba(255,255,255,0.1)' }}>
              WEB PREVIEW
            </span>
          )}
        </div>
      </header>

      {/* ================= 2. 主工作区 ================= */}
      <div className="workspace">
        <aside className="rail">
          <div className="rail-section-label">Audio Library</div>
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

          <div className="rail-section-label" style={{ marginTop: 12 }}>
            Engineering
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

          {/* 左侧底部双胶囊：用户身份胶囊 + 后端核心遥测 */}
          <div className="rail-footer">
            {user ? (
              <div className="user-capsule logged">
                <div className="user-avatar">{(user.nickname || user.username).slice(0, 1).toUpperCase()}</div>
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div className="user-name">{user.nickname}</div>
                  <div className="user-sub">@{user.username}</div>
                </div>
                <button className="icon-btn" onClick={handleLogout} title="安全退出登录">
                  <LogOut size={14} />
                </button>
              </div>
            ) : (
              <button className="user-capsule guest" onClick={() => setAuthOpen(true)}>
                <div className="user-avatar guest">
                  <LogIn size={14} />
                </div>
                <div style={{ minWidth: 0, flex: 1, textAlign: 'left' }}>
                  <div className="user-name">登录 / 注册</div>
                  <div className="user-sub">解锁歌单与听歌洞察</div>
                </div>
              </button>
            )}

            <div className="engine-pulse">
              <div className="pulse-head">
                <span>
                  <span className={`dot-live ${health ? '' : 'off'}`} />
                  {health ? 'Rust Core Online' : '后端离线'}
                </span>
                <Activity size={13} color="#60a5fa" />
              </div>
              <div className="pulse-kv">
                <span>DB</span>
                <b>{health?.db_driver ?? '--'}</b>
              </div>
              <div className="pulse-kv">
                <span>Cache</span>
                <b>{health?.cache_backend ?? '--'}</b>
              </div>
              <div className="pulse-kv">
                <span>Uptime</span>
                <b>{health ? `${health.uptime_secs}s` : '--'}</b>
              </div>
            </div>
          </div>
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
                      {lastCacheHit && <span style={{ color: '#34d399', fontWeight: 700 }}>CACHE HIT</span>}
                    </div>
                  )}
                </div>

                {tracks.length === 0 ? (
                  <>
                    <section className="hero-banner">
                      <div>
                        <div className="hero-eyebrow">
                          <AudioWaveform size={13} />
                          RUST ASYNC MULTI-SOURCE AUDIO ENGINE
                        </div>
                        <h1 className="hero-h1">高解析桌面声学工作台</h1>
                        <p className="hero-sub">
                          网易云 · QQ 音乐 · 酷我 · 咪咕四源全异步竞速解析，内置多节点无损容灾、Redis / Moka 缓存与 SQLite / PostgreSQL 云边双存储。
                        </p>
                      </div>
                      <button className="btn-glow" onClick={() => doSearch('孙燕姿')}>
                        <Play size={15} fill="currentColor" />
                        立刻试听
                      </button>
                    </section>

                    <div className="bento-grid">
                      {CURATED_SCENES.map((sc) => (
                        <button key={sc.kw} className="scene-card" onClick={() => doSearch(sc.kw)}>
                          <span className="scene-tag">{sc.tag}</span>
                          <span className="scene-title">{sc.title}</span>
                          <span className="scene-desc">{sc.desc}</span>
                        </button>
                      ))}
                    </div>
                  </>
                ) : (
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
                              <Disc3 size={18} color="#64748b" />
                            )}
                            <div className="cover-play-overlay">
                              <Play size={15} fill="currentColor" />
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
                          <div className="mono" style={{ fontSize: 12, color: 'var(--text-3)' }}>
                            {formatMs(t.duration_ms)}
                          </div>
                          {renderTrackActions(t)}
                        </div>
                      );
                    })}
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
              <div className="track-list">
                {favoriteTracks.length === 0 ? (
                  <div className="panel-card" style={{ alignItems: 'center', padding: 48, maxWidth: '100%' }}>
                    <Heart size={30} color="#64748b" />
                    <div style={{ color: 'var(--text-2)', fontSize: 13.5 }}>
                      收藏库为空，点击任意曲目右侧爱心即可持久化到后端数据库
                    </div>
                  </div>
                ) : (
                  favoriteTracks.map((t, i) => {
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
                          {t.cover_url ? <img src={t.cover_url} alt="" /> : <Disc3 size={18} color="#64748b" />}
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
                        <div className="mono" style={{ fontSize: 12, color: 'var(--text-3)' }}>
                          {formatMs(t.duration_ms)}
                        </div>
                        {renderTrackActions(t)}
                      </div>
                    );
                  })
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
                    <div
                      className="vinyl-cover"
                      style={{ display: 'grid', placeItems: 'center', background: 'rgba(255,255,255,0.04)' }}
                    >
                      <Disc3 size={70} color="#475569" />
                    </div>
                  )}
                  <div style={{ textAlign: 'center' }}>
                    <div style={{ fontSize: 18, fontWeight: 700 }}>{currentTrack?.title || '未在播放'}</div>
                    <div style={{ fontSize: 13, color: 'var(--text-2)', marginTop: 4 }}>
                      {currentTrack ? `${currentTrack.artists} · ${currentTrack.quality_label}` : '点播任意歌曲开启空间歌词'}
                    </div>
                  </div>
                </div>
                <div className="lyric-scroll">
                  {lyrics.length === 0 ? (
                    <div style={{ color: 'var(--text-3)', fontSize: 15 }}>暂无同步歌词</div>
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
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 16 }}>
                  <Sparkles size={18} color="#a855f7" />
                  AI 语义策展与点歌引擎
                </div>
                <div style={{ color: 'var(--text-2)', fontSize: 13 }}>
                  调用后端 <code className="mono">POST /api/v1/ai/recommend</code>。在根目录 <code className="mono">.env</code> 填入 <code className="mono">LLM_BASE_URL</code> 与 <code className="mono">LLM_API_KEY</code> 即可直连大模型。
                </div>
                <div style={{ display: 'flex', gap: 10 }}>
                  <input
                    className="field-input"
                    value={aiPrompt}
                    onChange={(e) => setAiPrompt(e.target.value)}
                    onKeyDown={(e) => e.key === 'Enter' && runAiRecommend()}
                    placeholder="例如：深夜写 Rust 后端，想要冷静极简、有未来感的音乐..."
                  />
                  <button className="btn-glow" onClick={runAiRecommend} disabled={aiLoading}>
                    {aiLoading ? '推理中...' : '生成策展'}
                  </button>
                </div>
                {aiResult && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 10, paddingTop: 6 }}>
                    <div style={{ fontSize: 13, color: '#cbd5e1' }}>{aiResult.summary}</div>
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
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 16 }}>
                  <Server size={18} color="#60a5fa" />
                  Rust 后端集群与云端切换
                </div>
                <div style={{ color: 'var(--text-2)', fontSize: 13 }}>
                  支持本地节点与未来部署到云服务器的域名一键热切换（实时接入 PostgreSQL + Redis）。
                </div>
                <div style={{ display: 'flex', gap: 10 }}>
                  <input
                    className="field-input"
                    value={serverInput}
                    onChange={(e) => setServerInput(e.target.value)}
                    placeholder="http://127.0.0.1:3080"
                  />
                  <button
                    className="btn-glow"
                    onClick={() => {
                      setServerBaseUrl(serverInput);
                      refreshSystem();
                      showToast('已更新后端节点地址');
                    }}
                  >
                    保存并重连
                  </button>
                </div>
                <div className="engine-pulse" style={{ marginTop: 4 }}>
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
                    <span>Endpoint</span>
                    <b>{getServerBaseUrl()}</b>
                  </div>
                </div>
              </div>
            )}
          </div>
        </main>
      </div>

      {/* ================= 3. 悬浮磨砂玻璃播放坞 ================= */}
      <footer className="floating-dock">
        <div className="dock-track" onClick={() => setTab(tab === 'lyrics' ? 'discover' : 'lyrics')}>
          <div className="dock-cover">
            {currentTrack?.cover_url ? (
              <img src={currentTrack.cover_url} alt="" />
            ) : (
              <Disc3 size={20} color="#64748b" />
            )}
          </div>
          <div style={{ minWidth: 0 }}>
            <div className="t-name" style={{ maxWidth: 195 }}>
              {currentTrack?.title || '等待选择曲目'}
            </div>
            <div className="t-sub" style={{ maxWidth: 195 }}>
              {currentTrack
                ? `${currentTrack.artists} · ${currentTrack.quality_label}`
                : 'MusicFree Studio Engine'}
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
            className="icon-btn"
            onClick={() => setTab(tab === 'lyrics' ? 'discover' : 'lyrics')}
            title="沉浸歌词剧场"
            style={{ color: tab === 'lyrics' ? '#60a5fa' : undefined }}
          >
            <Disc3 size={16} />
          </button>
          <Volume2 size={15} color="#9aa5ba" />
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
