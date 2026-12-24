import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  AudioWaveform,
  Disc3,
  Heart,
  Loader2,
  Pause,
  Play,
  Search,
  Server,
  SkipBack,
  SkipForward,
  Sparkles,
  Volume2,
} from 'lucide-react';
import {
  api,
  type AiRecommendData,
  type FavoriteRecord,
  getServerBaseUrl,
  type HealthStatus,
  type MusicSource,
  setServerBaseUrl,
  type SourceSearchStat,
  type Track,
} from './lib/api';
import { findActiveLyricIndex, formatMs, formatSec, type LyricLine, parseLrc } from './lib/lrc';

type Tab = 'discover' | 'favorites' | 'ai' | 'lyrics' | 'backend';

const ALL_SOURCES: { id: MusicSource; label: string }[] = [
  { id: 'netease', label: '网易云' },
  { id: 'qq', label: 'QQ 音乐' },
  { id: 'kuwo', label: '酷我' },
  { id: 'migu', label: '咪咕' },
];

export default function App() {
  const [tab, setTab] = useState<Tab>('discover');
  const [query, setQuery] = useState('');
  const [selectedSources, setSelectedSources] = useState<MusicSource[]>(['netease', 'qq', 'kuwo', 'migu']);
  const [tracks, setTracks] = useState<Track[]>([]);
  const [sourceStats, setSourceStats] = useState<SourceSearchStat[]>([]);
  const [searching, setSearching] = useState(false);
  const [lastLatency, setLastLatency] = useState<number | null>(null);
  const [lastCacheHit, setLastCacheHit] = useState(false);

  const [favorites, setFavorites] = useState<FavoriteRecord[]>([]);
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [serverInput, setServerInput] = useState(getServerBaseUrl());

  // 播放器状态
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [playlist, setPlaylist] = useState<Track[]>([]);
  const [currentIndex, setCurrentIndex] = useState(-1);
  const [playing, setPlaying] = useState(false);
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

  const refreshSystem = async () => {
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
      /* ignore */
    }
  };

  useEffect(() => {
    refreshSystem();
    const timer = setInterval(refreshSystem, 15000);
    return () => clearInterval(timer);
  }, []);

  useEffect(() => {
    if (audioRef.current) audioRef.current.volume = volume;
  }, [volume]);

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
    } catch (e) {
      console.error('search failed:', e);
    } finally {
      setSearching(false);
    }
  };

  const playTrackList = async (list: Track[], idx: number) => {
    const target = list[idx];
    if (!target) return;
    setPlaylist(list);
    setCurrentIndex(idx);
    setLyrics([]);
    setCurrentTime(0);

    const audio = audioRef.current;
    if (audio) {
      audio.src = api.playUrl(target.source, target.source_id);
      audio.play().catch((err) => console.error('play failed:', err));
    }

    try {
      const lr = await api.lyric(target.source, target.source_id);
      if (lr.code === 0 && lr.data) {
        setLyrics(parseLrc(lr.data.lrc));
      }
    } catch {
      /* ignore */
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

  const toggleFavorite = async (track: Track) => {
    if (favIdSet.has(track.id)) {
      await api.removeFavorite(track.id);
    } else {
      await api.addFavorite(track);
    }
    const f = await api.listFavorites();
    if (f.code === 0 && f.data) setFavorites(f.data);
  };

  const runAiRecommend = async () => {
    if (!aiPrompt.trim()) return;
    setAiLoading(true);
    try {
      const res = await api.aiRecommend(aiPrompt);
      if (res.code === 0 && res.data) setAiResult(res.data);
    } finally {
      setAiLoading(false);
    }
  };

  const qualityClass = (label: string) => {
    if (label.includes('母带')) return 'q-badge q-master';
    if (label.includes('Hi-Res')) return 'q-badge q-hires';
    if (label.includes('无损')) return 'q-badge q-lossless';
    return 'q-badge q-high';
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

  return (
    <div className="app-shell">
      <audio
        ref={audioRef}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime)}
        onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
        onEnded={() => playNext(1)}
      />

      {/* 左侧栏 */}
      <aside className="sidebar">
        <div className="brand">
          <div className="brand-mark">
            <AudioWaveform size={19} />
          </div>
          <div>
            <div className="brand-name">MusicFree</div>
            <div className="brand-tag">Rust Studio Core</div>
          </div>
        </div>

        <nav className="nav-group">
          <button className={`nav-item ${tab === 'discover' ? 'active' : ''}`} onClick={() => setTab('discover')}>
            <Search size={16} />
            发现与检索
          </button>
          <button className={`nav-item ${tab === 'favorites' ? 'active' : ''}`} onClick={() => setTab('favorites')}>
            <Heart size={16} />
            我的收藏
            <span className="nav-badge">{favorites.length}</span>
          </button>
          <button className={`nav-item ${tab === 'ai' ? 'active' : ''}`} onClick={() => setTab('ai')}>
            <Sparkles size={16} />
            AI 策展室
          </button>
          <button className={`nav-item ${tab === 'lyrics' ? 'active' : ''}`} onClick={() => setTab('lyrics')}>
            <Disc3 size={16} />
            沉浸歌词
          </button>
          <button className={`nav-item ${tab === 'backend' ? 'active' : ''}`} onClick={() => setTab('backend')}>
            <Server size={16} />
            后端控制台
          </button>
        </nav>

        <div className="telemetry-card">
          <div className="telemetry-head">
            <span>
              <span className={`status-dot ${health ? 'online' : 'offline'}`} />
              {health ? 'Rust Core Online' : '后端未连接'}
            </span>
            <Activity size={13} />
          </div>
          <div className="telemetry-row">
            <span>Database</span>
            <span>{health?.db_driver ?? '--'}</span>
          </div>
          <div className="telemetry-row">
            <span>Cache</span>
            <span>{health?.cache_backend ?? '--'}</span>
          </div>
          <div className="telemetry-row">
            <span>Uptime</span>
            <span>{health ? `${health.uptime_secs}s` : '--'}</span>
          </div>
        </div>
      </aside>

      {/* 右侧主区域 */}
      <main className="main-stage">
        <header className="topbar">
          <div className="search-box">
            <Search size={15} color="#8a95ad" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && doSearch()}
              placeholder="搜索歌曲、歌手或专辑（Rust 四源全异步并发）..."
            />
          </div>
          <button className="btn-primary" onClick={() => doSearch()} disabled={searching}>
            {searching ? <Loader2 size={15} className="spin" /> : <Search size={15} />}
            {searching ? '检索中' : '搜索'}
          </button>
          {lastLatency !== null && (
            <div className="meta-pill">
              <span>{lastLatency} ms</span>
              {lastCacheHit && <span className="cache-hit">CACHE HIT</span>}
            </div>
          )}
        </header>

        {tab === 'discover' && (
          <>
            <div className="source-bar">
              {ALL_SOURCES.map((s) => {
                const active = selectedSources.includes(s.id);
                const stat = sourceStats.find((st) => st.source === s.id);
                return (
                  <button
                    key={s.id}
                    className={`chip ${active ? 'active' : ''}`}
                    onClick={() =>
                      setSelectedSources((prev) =>
                        prev.includes(s.id) ? prev.filter((x) => x !== s.id) : [...prev, s.id],
                      )
                    }
                  >
                    <span>{s.label}</span>
                    {stat && <span className="chip-stat">{stat.count} · {stat.latency_ms}ms</span>}
                  </button>
                );
              })}
            </div>

            <div className="content-scroll">
              {tracks.length === 0 ? (
                <div className="empty-state">
                  <AudioWaveform size={36} strokeWidth={1.5} />
                  <div style={{ color: '#cbd5e1', fontWeight: 600 }}>MusicFree · 高性能全栈音频工作台</div>
                  <div style={{ fontSize: 13 }}>输入任意歌手或曲目，体验 Rust 异步并发检索与 Redis/Moka 毫秒级缓存命中</div>
                  <div style={{ display: 'flex', gap: 8, marginTop: 8 }}>
                    {['周杰伦', '陶喆', '陈奕迅', 'Daft Punk', '坂本龙一'].map((kw) => (
                      <button key={kw} className="btn-ghost" onClick={() => doSearch(kw)}>
                        {kw}
                      </button>
                    ))}
                  </div>
                </div>
              ) : (
                <table className="track-table">
                  <thead>
                    <tr>
                      <th style={{ width: 44 }}>#</th>
                      <th>曲目</th>
                      <th>专辑</th>
                      <th style={{ width: 96 }}>音质</th>
                      <th style={{ width: 84 }}>音源</th>
                      <th style={{ width: 72 }}>时长</th>
                      <th style={{ width: 64 }}>操作</th>
                    </tr>
                  </thead>
                  <tbody>
                    {tracks.map((t, i) => {
                      const isCur = currentTrack?.id === t.id;
                      const isFav = favIdSet.has(t.id);
                      return (
                        <tr
                          key={t.id}
                          className={`track-row ${isCur ? 'playing' : ''}`}
                          onDoubleClick={() => playTrackList(tracks, i)}
                          onClick={() => playTrackList(tracks, i)}
                        >
                          <td className="mono">{String(i + 1).padStart(2, '0')}</td>
                          <td>
                            <div className="track-main">
                              <img
                                className="track-cover"
                                src={t.cover_url || ''}
                                alt=""
                                onError={(e) => (e.currentTarget.style.visibility = 'hidden')}
                              />
                              <div>
                                <div className="track-title">{t.title}</div>
                                <div className="track-artist">{t.artists}</div>
                              </div>
                            </div>
                          </td>
                          <td style={{ color: 'var(--text-dim)', maxWidth: 180, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                            {t.album || '—'}
                          </td>
                          <td>
                            <span className={qualityClass(t.quality_label)}>{t.quality_label}</span>
                          </td>
                          <td className="mono">{t.source.toUpperCase()}</td>
                          <td className="mono">{formatMs(t.duration_ms)}</td>
                          <td onClick={(e) => e.stopPropagation()}>
                            <button
                              className={`icon-btn ${isFav ? 'faved' : ''}`}
                              onClick={() => toggleFavorite(t)}
                              title="收藏"
                            >
                              <Heart size={15} fill={isFav ? 'currentColor' : 'none'} />
                            </button>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              )}
            </div>
          </>
        )}

        {tab === 'favorites' && (
          <div className="content-scroll" style={{ paddingTop: 18 }}>
            {favoriteTracks.length === 0 ? (
              <div className="empty-state">
                <Heart size={32} strokeWidth={1.5} />
                <div>收藏库为空，点击曲目右侧爱心即可持久化到数据库（SQLite / PostgreSQL）</div>
              </div>
            ) : (
              <table className="track-table">
                <thead>
                  <tr>
                    <th style={{ width: 44 }}>#</th>
                    <th>曲目</th>
                    <th>音质</th>
                    <th>音源</th>
                    <th>操作</th>
                  </tr>
                </thead>
                <tbody>
                  {favoriteTracks.map((t, i) => (
                    <tr key={t.id} className="track-row" onClick={() => playTrackList(favoriteTracks, i)}>
                      <td className="mono">{String(i + 1).padStart(2, '0')}</td>
                      <td>
                        <div className="track-main">
                          <img className="track-cover" src={t.cover_url || ''} alt="" />
                          <div>
                            <div className="track-title">{t.title}</div>
                            <div className="track-artist">{t.artists}</div>
                          </div>
                        </div>
                      </td>
                      <td><span className={qualityClass(t.quality_label)}>{t.quality_label}</span></td>
                      <td className="mono">{t.source.toUpperCase()}</td>
                      <td onClick={(e) => e.stopPropagation()}>
                        <button className="icon-btn faved" onClick={() => toggleFavorite(t)}>
                          <Heart size={15} fill="currentColor" />
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        )}

        {tab === 'ai' && (
          <div className="content-scroll" style={{ paddingTop: 22 }}>
            <div className="studio-card">
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 16 }}>
                <Sparkles size={18} color="#8b5cf6" />
                AI 语义策展与点歌引擎（后端练手入口）
              </div>
              <div style={{ color: 'var(--text-dim)', fontSize: 13 }}>
                请求会发往后端 <code className="mono">POST /api/v1/ai/recommend</code>。在根目录 <code className="mono">.env</code> 配置 <code className="mono">LLM_BASE_URL</code> 与 <code className="mono">LLM_API_KEY</code> 后即可直连真实大模型。
              </div>
              <div style={{ display: 'flex', gap: 10 }}>
                <input
                  className="studio-input"
                  value={aiPrompt}
                  onChange={(e) => setAiPrompt(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && runAiRecommend()}
                  placeholder="例如：深夜写 Rust 代码，想要冷静有科技感的氛围音乐..."
                />
                <button className="btn-primary" onClick={runAiRecommend} disabled={aiLoading}>
                  {aiLoading ? '推理中...' : '生成推荐'}
                </button>
              </div>
              {aiResult && (
                <div style={{ paddingTop: 8, display: 'flex', flexDirection: 'column', gap: 10 }}>
                  <div style={{ fontSize: 13, color: '#cbd5e1' }}>{aiResult.summary}</div>
                  <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                    {aiResult.keywords.map((kw) => (
                      <button key={kw} className="btn-ghost" onClick={() => doSearch(kw)}>
                        检索「{kw}」
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </div>
        )}

        {tab === 'lyrics' && (
          <div className="content-scroll">
            <div className="lyric-stage">
              <div className="lyric-art-card">
                {currentTrack?.cover_url ? (
                  <img className="lyric-art" src={currentTrack.cover_url} alt="" />
                ) : (
                  <div className="lyric-art" style={{ display: 'grid', placeItems: 'center', background: 'rgba(255,255,255,0.04)' }}>
                    <Disc3 size={64} color="#5a647a" />
                  </div>
                )}
                <div style={{ textAlign: 'center' }}>
                  <div style={{ fontSize: 17, fontWeight: 700 }}>{currentTrack?.title || '未在播放'}</div>
                  <div style={{ fontSize: 13, color: 'var(--text-dim)', marginTop: 4 }}>{currentTrack?.artists || '选择一首曲目开启空间歌词'}</div>
                </div>
              </div>
              <div className="lyric-list">
                {lyrics.length === 0 ? (
                  <div style={{ color: 'var(--text-muted)' }}>暂无同步歌词</div>
                ) : (
                  lyrics.map((l, idx) => (
                    <div key={`${l.time}-${idx}`} className={`lyric-line ${idx === activeLyricIdx ? 'active' : ''}`}>
                      {l.text}
                    </div>
                  ))
                )}
              </div>
            </div>
          </div>
        )}

        {tab === 'backend' && (
          <div className="content-scroll" style={{ paddingTop: 22 }}>
            <div className="studio-card">
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 700, fontSize: 16 }}>
                <Server size={18} color="#5b8cff" />
                后端节点与云端切换
              </div>
              <div style={{ color: 'var(--text-dim)', fontSize: 13 }}>
                支持无缝切换本地开发节点与未来部署到云服务器的域名（如 <code className="mono">https://api.yourdomain.com</code>）。
              </div>
              <div style={{ display: 'flex', gap: 10 }}>
                <input
                  className="studio-input"
                  value={serverInput}
                  onChange={(e) => setServerInput(e.target.value)}
                  placeholder="http://127.0.0.1:3080"
                />
                <button
                  className="btn-primary"
                  onClick={() => {
                    setServerBaseUrl(serverInput);
                    refreshSystem();
                  }}
                >
                  保存并重连
                </button>
              </div>
              <div className="telemetry-card" style={{ marginTop: 6 }}>
                <div className="telemetry-row">
                  <span>Service</span>
                  <span>{health?.service ?? 'offline'}</span>
                </div>
                <div className="telemetry-row">
                  <span>Database Driver</span>
                  <span>{health?.db_driver ?? '--'}</span>
                </div>
                <div className="telemetry-row">
                  <span>Cache Backend</span>
                  <span>{health?.cache_backend ?? '--'}</span>
                </div>
                <div className="telemetry-row">
                  <span>API Endpoint</span>
                  <span>{getServerBaseUrl()}</span>
                </div>
              </div>
            </div>
          </div>
        )}
      </main>

      {/* 底部精密播放器 */}
      <footer className="player-bar">
        <div className="now-playing">
          {currentTrack?.cover_url ? (
            <img className="track-cover" src={currentTrack.cover_url} alt="" />
          ) : (
            <div className="track-cover" style={{ display: 'grid', placeItems: 'center' }}>
              <Disc3 size={18} color="#5a647a" />
            </div>
          )}
          <div style={{ minWidth: 0 }}>
            <div className="track-title" style={{ maxWidth: 185 }}>
              {currentTrack?.title || '等待播放'}
            </div>
            <div className="track-artist" style={{ maxWidth: 185 }}>
              {currentTrack ? `${currentTrack.artists} · ${currentTrack.quality_label}` : 'MusicFree Studio'}
            </div>
          </div>
        </div>

        <div className="player-center">
          <div className="controls">
            <button className="icon-btn" onClick={() => playNext(-1)}>
              <SkipBack size={17} />
            </button>
            <button className="play-btn" onClick={togglePlay}>
              {playing ? <Pause size={18} fill="currentColor" /> : <Play size={18} fill="currentColor" />}
            </button>
            <button className="icon-btn" onClick={() => playNext(1)}>
              <SkipForward size={17} />
            </button>
          </div>
          <div className="progress-row">
            <span className="mono">{formatSec(currentTime)}</span>
            <input
              type="range"
              className="slider"
              min={0}
              max={duration || 100}
              value={currentTime}
              onChange={(e) => {
                const v = Number(e.target.value);
                if (audioRef.current) audioRef.current.currentTime = v;
                setCurrentTime(v);
              }}
            />
            <span className="mono">{formatSec(duration)}</span>
          </div>
        </div>

        <div className="player-right">
          {currentTrack && (
            <button
              className={`icon-btn ${favIdSet.has(currentTrack.id) ? 'faved' : ''}`}
              onClick={() => toggleFavorite(currentTrack)}
            >
              <Heart size={16} fill={favIdSet.has(currentTrack.id) ? 'currentColor' : 'none'} />
            </button>
          )}
          <Volume2 size={16} color="#8a95ad" />
          <input
            type="range"
            className="slider"
            style={{ maxWidth: 96 }}
            min={0}
            max={1}
            step={0.02}
            value={volume}
            onChange={(e) => setVolume(Number(e.target.value))}
          />
        </div>
      </footer>
    </div>
  );
}
