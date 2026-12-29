/**
 * =============================================================================
 * 右侧悬浮曜石毛玻璃播放队列组件（QueueDrawer）
 * 核心设计亮点：
 *   1. 悬浮于主舞台顶栏下方与播放底栏上方，彻底避免遮挡窗控与头像，支持硬件加速丝滑开合；
 *   2. 顶部「正在播放」聚焦卡采用局部封面微溶底光晕 + 2px 实时播放进度微条；
 *   3. 唱片感曲目行支持静默时长 / 悬浮快捷操作切换（下一首插队、红心、加入歌单、单曲移除）；
 *   4. 零外部依赖原生 Pointer Events 拖拽调序（兼容 Windows Tauri WebView2 与纯 Web 预览）；
 *   5. 队列内实时搜索、一键定位当前播放（脉冲高亮）、两步防误触清空与精致空态一键起播。
 * =============================================================================
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  Check,
  Compass,
  Disc3,
  GripVertical,
  Heart,
  ListStart,
  Loader2,
  LocateFixed,
  Pause,
  Play,
  Plus,
  Repeat,
  Repeat1,
  Search,
  Shuffle,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import type { Track } from '../lib/api';
import { formatMs, formatSec } from '../lib/lrc';
import { ArtistLinks } from './ArtistLinks';

/** 播放器循环与随机模式 */
export type PlayMode = 'loop' | 'single' | 'shuffle';

export interface QueueDrawerProps {
  open: boolean;
  playlist: Track[];
  currentIndex: number;
  playing: boolean;
  buffering: boolean;
  playMode: PlayMode;
  currentTime: number;
  duration: number;
  favIdSet: Set<string>;
  downloadedIds: Set<string>;
  quickStartFavoriteCount: number;
  canQuickStartDiscover: boolean;
  onClose: () => void;
  onPlayAt: (index: number) => void;
  onTogglePlay: () => void;
  onCyclePlayMode: () => void;
  onMoveToNext: (index: number) => void;
  onReorder: (fromIndex: number, toIndex: number) => void;
  onRemoveAt: (index: number) => void;
  onClear: () => void;
  onToggleFavorite: (track: Track) => void;
  onOpenAddMenu: (e: React.MouseEvent, track: Track) => void;
  onOpenArtist: (name: string) => void;
  onQuickPlayFavorites: () => void;
  onQuickPlayDiscover: () => void;
  onExploreDiscover: () => void;
}

interface FilteredQueueEntry {
  track: Track;
  originalIndex: number;
}

interface DragState {
  fromIndex: number;
  dropSlot: number;
  active: boolean;
  pointerX: number;
  pointerY: number;
}

/** 音质内联纤细描边标签样式 */
function qualityInlineClass(label: string): string {
  if (label.includes('母带') || label.includes('Hi-Res')) return 'q-tag hi';
  if (label.includes('无损')) return 'q-tag sq';
  return 'q-tag';
}

/** 汇总队列总时长（紧凑中文表述） */
function formatQueueTotalDuration(tracks: Track[]): string {
  const totalSec = Math.round(tracks.reduce((acc, t) => acc + (t.duration_ms || 0), 0) / 1000);
  if (totalSec <= 0) return '';
  const mins = Math.max(1, Math.round(totalSec / 60));
  if (mins < 60) return `${mins} 分钟`;
  const hours = Math.floor(mins / 60);
  const rem = mins % 60;
  return rem > 0 ? `${hours} 小时 ${rem} 分钟` : `${hours} 小时`;
}

/** 获取播放模式标签与提示 */
function getPlayModeLabel(mode: PlayMode): string {
  if (mode === 'single') return '单曲循环';
  if (mode === 'shuffle') return '随机播放';
  return '列表循环';
}

/** 带自动容错回退的微型专辑封面 */
function QueueCover({ url, iconSize = 16 }: { url?: string | null; iconSize?: number }) {
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [url]);

  if (!url || failed) {
    return <Disc3 size={iconSize} className="muted-icon" />;
  }
  return <img src={url} alt="" loading="lazy" onError={() => setFailed(true)} />;
}

export function QueueDrawer({
  open,
  playlist,
  currentIndex,
  playing,
  buffering,
  playMode,
  currentTime,
  duration,
  favIdSet,
  downloadedIds,
  quickStartFavoriteCount,
  canQuickStartDiscover,
  onClose,
  onPlayAt,
  onTogglePlay,
  onCyclePlayMode,
  onMoveToNext,
  onReorder,
  onRemoveAt,
  onClear,
  onToggleFavorite,
  onOpenAddMenu,
  onOpenArtist,
  onQuickPlayFavorites,
  onQuickPlayDiscover,
  onExploreDiscover,
}: QueueDrawerProps) {
  const [searchOpen, setSearchOpen] = useState(false);
  const [filterText, setFilterText] = useState('');
  const [confirmClear, setConfirmClear] = useState(false);
  const [pulseIndex, setPulseIndex] = useState<number | null>(null);
  const [dragState, setDragState] = useState<DragState | null>(null);

  const listRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const rowRefs = useRef<Map<number, HTMLDivElement>>(new Map());
  const pulseTimerRef = useRef<number | null>(null);
  const dragSessionRef = useRef<{
    fromIndex: number;
    startY: number;
    active: boolean;
    dropSlot: number;
    pointerY: number;
  } | null>(null);
  const autoScrollRafRef = useRef<number | null>(null);
  const onReorderRef = useRef(onReorder);
  const playlistLenRef = useRef(playlist.length);

  onReorderRef.current = onReorder;
  playlistLenRef.current = playlist.length;

  const currentTrack = currentIndex >= 0 && currentIndex < playlist.length ? playlist[currentIndex] : null;
  const normalizedFilter = filterText.trim().toLowerCase();
  const isFiltering = searchOpen && normalizedFilter.length > 0;
  const canDrag = !isFiltering && playlist.length > 1;
  const totalDurationText = useMemo(() => formatQueueTotalDuration(playlist), [playlist]);
  const progressPct = duration > 0 ? Math.min(100, Math.max(0, (currentTime / duration) * 100)) : 0;

  const visibleEntries = useMemo<FilteredQueueEntry[]>(() => {
    if (!isFiltering) {
      return playlist.map((track, originalIndex) => ({ track, originalIndex }));
    }
    return playlist.reduce<FilteredQueueEntry[]>((acc, track, originalIndex) => {
      const hay = `${track.title} ${track.artists} ${track.album}`.toLowerCase();
      if (hay.includes(normalizedFilter)) {
        acc.push({ track, originalIndex });
      }
      return acc;
    }, []);
  }, [playlist, isFiltering, normalizedFilter]);

  /** 触发指定曲目行的定位高亮脉冲 */
  const triggerLocatePulse = useCallback((idx: number) => {
    if (pulseTimerRef.current) {
      window.clearTimeout(pulseTimerRef.current);
    }
    setPulseIndex(idx);
    pulseTimerRef.current = window.setTimeout(() => {
      setPulseIndex(null);
      pulseTimerRef.current = null;
    }, 1100);
  }, []);

  /** 平滑滚动并定位至当前正在播放曲目 */
  const scrollToCurrent = useCallback(
    (highlight: boolean) => {
      if (currentIndex < 0) return;
      const runScroll = () => {
        const el = rowRefs.current.get(currentIndex);
        if (el) {
          el.scrollIntoView({
            block: highlight ? 'center' : 'nearest',
            behavior: 'smooth',
          });
          if (highlight) triggerLocatePulse(currentIndex);
        }
      };

      if (highlight && (searchOpen || filterText)) {
        setFilterText('');
        setSearchOpen(false);
        window.requestAnimationFrame(() => window.requestAnimationFrame(runScroll));
      } else {
        window.requestAnimationFrame(runScroll);
      }
    },
    [currentIndex, searchOpen, filterText, triggerLocatePulse],
  );

  // 抽屉打开时自动将当前曲目滚入视野；关闭时重置临时搜索与清空确认状态
  useEffect(() => {
    if (open) {
      if (currentIndex >= 0) {
        const raf = window.requestAnimationFrame(() => {
          const el = rowRefs.current.get(currentIndex);
          el?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
        });
        return () => window.cancelAnimationFrame(raf);
      }
      return undefined;
    }
    setConfirmClear(false);
    setSearchOpen(false);
    setFilterText('');
    return undefined;
    // 仅在抽屉开合状态变化时自动对齐视野
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  // 队列少于 2 首时自动收起搜索框；清空时重置确认态
  useEffect(() => {
    if (playlist.length < 2 && searchOpen) {
      setSearchOpen(false);
      setFilterText('');
    }
    if (playlist.length === 0 && confirmClear) {
      setConfirmClear(false);
    }
  }, [playlist.length, searchOpen, confirmClear]);

  // 打开搜索框时自动聚焦
  useEffect(() => {
    if (searchOpen) {
      const raf = window.requestAnimationFrame(() => {
        searchInputRef.current?.focus();
      });
      return () => window.cancelAnimationFrame(raf);
    }
    return undefined;
  }, [searchOpen]);

  // 两步清空确认 3 秒自动复原
  useEffect(() => {
    if (!confirmClear) return undefined;
    const timer = window.setTimeout(() => setConfirmClear(false), 3000);
    return () => window.clearTimeout(timer);
  }, [confirmClear]);

  // 卸载清理定时器与滚动帧
  useEffect(() => {
    return () => {
      if (pulseTimerRef.current) window.clearTimeout(pulseTimerRef.current);
      if (autoScrollRafRef.current) window.cancelAnimationFrame(autoScrollRafRef.current);
    };
  }, []);

  /** 根据指针 Y 坐标实时计算插入槽位（0..playlist.length） */
  const computeDropSlot = useCallback((clientY: number): number => {
    const count = playlistLenRef.current;
    let slot = count;
    for (let i = 0; i < count; i += 1) {
      const el = rowRefs.current.get(i);
      if (!el) continue;
      const rect = el.getBoundingClientRect();
      if (clientY < rect.top + rect.height / 2) {
        slot = i;
        break;
      }
    }
    return slot;
  }, []);

  /** 启动零依赖 Pointer Events 拖拽排序 */
  const handleStartDrag = useCallback(
    (e: React.PointerEvent<HTMLButtonElement>, fromIndex: number) => {
      if (!canDrag || e.button !== 0) return;
      e.preventDefault();
      e.stopPropagation();

      dragSessionRef.current = {
        fromIndex,
        startY: e.clientY,
        active: false,
        dropSlot: fromIndex,
        pointerY: e.clientY,
      };

      const stepAutoScroll = () => {
        const session = dragSessionRef.current;
        const container = listRef.current;
        if (!session || !session.active || !container) {
          autoScrollRafRef.current = null;
          return;
        }
        const rect = container.getBoundingClientRect();
        const edge = 44;
        let delta = 0;
        if (session.pointerY < rect.top + edge) {
          delta = -Math.max(3, Math.round(((rect.top + edge - session.pointerY) / edge) * 12));
        } else if (session.pointerY > rect.bottom - edge) {
          delta = Math.max(3, Math.round(((session.pointerY - (rect.bottom - edge)) / edge) * 12));
        }
        if (delta !== 0) {
          container.scrollTop += delta;
          const nextSlot = computeDropSlot(session.pointerY);
          if (nextSlot !== session.dropSlot) {
            session.dropSlot = nextSlot;
            setDragState((prev) => (prev ? { ...prev, dropSlot: nextSlot } : prev));
          }
        }
        autoScrollRafRef.current = window.requestAnimationFrame(stepAutoScroll);
      };

      const onPointerMove = (ev: PointerEvent) => {
        const session = dragSessionRef.current;
        if (!session) return;
        session.pointerY = ev.clientY;

        if (!session.active) {
          if (Math.abs(ev.clientY - session.startY) < 4) return;
          session.active = true;
          if (!autoScrollRafRef.current) {
            autoScrollRafRef.current = window.requestAnimationFrame(stepAutoScroll);
          }
        }

        const nextSlot = computeDropSlot(ev.clientY);
        session.dropSlot = nextSlot;
        setDragState({
          fromIndex: session.fromIndex,
          dropSlot: nextSlot,
          active: true,
          pointerX: ev.clientX,
          pointerY: ev.clientY,
        });
      };

      const finishDrag = (commit: boolean) => {
        window.removeEventListener('pointermove', onPointerMove);
        window.removeEventListener('pointerup', onPointerUp);
        window.removeEventListener('pointercancel', onPointerCancel);
        if (autoScrollRafRef.current) {
          window.cancelAnimationFrame(autoScrollRafRef.current);
          autoScrollRafRef.current = null;
        }

        const session = dragSessionRef.current;
        dragSessionRef.current = null;
        setDragState(null);

        if (commit && session && session.active) {
          const { fromIndex: from, dropSlot } = session;
          const toIndex = dropSlot > from ? dropSlot - 1 : dropSlot;
          if (toIndex !== from && toIndex >= 0 && toIndex < playlistLenRef.current) {
            onReorderRef.current(from, toIndex);
          }
        }
      };

      const onPointerUp = () => finishDrag(true);
      const onPointerCancel = () => finishDrag(false);

      window.addEventListener('pointermove', onPointerMove);
      window.addEventListener('pointerup', onPointerUp);
      window.addEventListener('pointercancel', onPointerCancel);
    },
    [canDrag, computeDropSlot],
  );

  const draggedTrack =
    dragState?.active && dragState.fromIndex >= 0 && dragState.fromIndex < playlist.length
      ? playlist[dragState.fromIndex]
      : null;

  const nextLogicalIndex =
    playMode !== 'shuffle' && playlist.length > 1 && currentIndex >= 0
      ? (currentIndex + 1) % playlist.length
      : -1;

  const isImmediateNext = (idx: number) =>
    currentIndex >= 0 ? idx === currentIndex + 1 : idx === 0;

  return (
    <aside
      className={`queue-drawer ${open ? 'open' : ''}`}
      aria-label="播放队列"
      aria-hidden={!open}
    >
      {/* 1. 精密头部：标题、曲目数/总时长统计、搜索/定位/防误触清空/关闭 */}
      <header className="qd-head">
        <div className="qd-head-title-group">
          <h2 className="qd-title">播放队列</h2>
          {playlist.length > 0 && (
            <span className="qd-count-pill mono">{playlist.length}</span>
          )}
          {totalDurationText && <span className="qd-meta-dur mono">{totalDurationText}</span>}
        </div>

        <div className="qd-head-ops">
          {playlist.length >= 2 && (
            <button
              type="button"
              className={`qd-tool-btn ${searchOpen ? 'active' : ''}`}
              title={searchOpen ? '收起搜索' : '筛选队列歌曲'}
              onClick={() => {
                setConfirmClear(false);
                setSearchOpen((prev) => {
                  if (prev) setFilterText('');
                  return !prev;
                });
              }}
            >
              <Search size={15} />
            </button>
          )}

          {currentTrack && (
            <button
              type="button"
              className="qd-tool-btn"
              title="定位到当前播放"
              onClick={() => {
                setConfirmClear(false);
                scrollToCurrent(true);
              }}
            >
              <LocateFixed size={15} />
            </button>
          )}

          {playlist.length > 0 &&
            (confirmClear ? (
              <button
                type="button"
                className="qd-confirm-clear-btn"
                title="再次点击确认清空全部播放队列"
                onClick={() => {
                  setConfirmClear(false);
                  onClear();
                }}
              >
                确认清空？
              </button>
            ) : (
              <button
                type="button"
                className="qd-tool-btn danger"
                title="清空播放队列"
                onClick={() => setConfirmClear(true)}
              >
                <Trash2 size={15} />
              </button>
            ))}

          <button
            type="button"
            className="qd-tool-btn"
            title="关闭播放队列 (Esc)"
            onClick={onClose}
          >
            <X size={16} />
          </button>
        </div>
      </header>

      {/* 2. 可展开内联队列搜索栏 */}
      {searchOpen && playlist.length >= 2 && (
        <div className="qd-search-wrap">
          <div className="qd-search-box">
            <Search size={13.5} className="muted-icon" />
            <input
              ref={searchInputRef}
              className="qd-search-input"
              value={filterText}
              onChange={(e) => setFilterText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  e.stopPropagation();
                  if (filterText.trim()) {
                    setFilterText('');
                  } else {
                    setSearchOpen(false);
                  }
                }
              }}
              placeholder="筛选歌名、歌手或专辑..."
            />
            {isFiltering && (
              <span className="qd-search-ratio mono">
                {visibleEntries.length}/{playlist.length}
              </span>
            )}
            {filterText && (
              <button
                type="button"
                className="qd-search-clear"
                title="清空筛选词"
                onClick={() => setFilterText('')}
              >
                <X size={13} />
              </button>
            )}
          </div>
        </div>
      )}

      {/* 3. 次级控制条：播放模式切换与位置概览 */}
      {playlist.length > 0 && (
        <div className="qd-subbar">
          <button
            type="button"
            className={`qd-mode-pill ${playMode !== 'loop' ? 'accent' : ''}`}
            onClick={onCyclePlayMode}
            title="点击切换播放模式"
          >
            {playMode === 'single' ? (
              <Repeat1 size={13.5} />
            ) : playMode === 'shuffle' ? (
              <Shuffle size={13.5} />
            ) : (
              <Repeat size={13.5} />
            )}
            <span>{getPlayModeLabel(playMode)}</span>
          </button>

          <span className="qd-pos-hint mono">
            {isFiltering
              ? `匹配 ${visibleEntries.length} 首`
              : currentIndex >= 0
                ? `${currentIndex + 1} / ${playlist.length}`
                : `${playlist.length} 首待播`}
          </span>
        </div>
      )}

      {/* 4. 顶部「正在播放」局部柔光聚焦卡 */}
      {currentTrack && (
        <div className="qd-now-section">
          <div className="qd-now-card">
            {currentTrack.cover_url && (
              <div
                className="qd-now-ambient"
                style={{ backgroundImage: `url(${currentTrack.cover_url})` }}
              />
            )}
            <div className="qd-now-eyebrow">
              <span className="qd-now-status">
                <span className={`qd-live-dot ${playing ? 'playing' : ''}`} />
                <span>{buffering ? '正在缓冲' : playing ? '正在播放' : '已暂停'}</span>
              </span>
              <span className="qd-now-time mono">
                {formatSec(currentTime)} / {formatSec(duration)}
              </span>
            </div>

            <div className="qd-now-body">
              <button
                type="button"
                className="qd-now-cover"
                onClick={onTogglePlay}
                title={playing ? '暂停播放' : '继续播放'}
              >
                <QueueCover url={currentTrack.cover_url} iconSize={20} />
                <span className={`qd-now-cover-overlay ${playing || buffering ? 'always' : ''}`}>
                  {buffering ? (
                    <Loader2 size={16} className="spin" />
                  ) : playing ? (
                    <>
                      <span className="qd-eq-resting eq-bars">
                        <i />
                        <i />
                        <i />
                      </span>
                      <Pause size={16} fill="currentColor" className="qd-hover-icon" />
                    </>
                  ) : (
                    <Play size={16} fill="currentColor" style={{ marginLeft: 1 }} />
                  )}
                </span>
              </button>

              <div className="qd-now-info">
                <div
                  className="qd-now-title"
                  title="点击定位到队列中的当前曲目"
                  onClick={() => scrollToCurrent(true)}
                >
                  {currentTrack.title}
                </div>
                <div className="qd-now-sub">
                  <span className={qualityInlineClass(currentTrack.quality_label)}>
                    {currentTrack.quality_label}
                  </span>
                  <ArtistLinks
                    artists={currentTrack.artists}
                    onOpenArtist={onOpenArtist}
                    className="qd-artist-text"
                  />
                </div>
              </div>

              <div className="qd-now-ops">
                <button
                  type="button"
                  className={`qd-row-btn ${favIdSet.has(currentTrack.id) ? 'faved' : ''}`}
                  title={favIdSet.has(currentTrack.id) ? '取消喜欢' : '喜欢'}
                  onClick={() => onToggleFavorite(currentTrack)}
                >
                  <Heart
                    size={15}
                    fill={favIdSet.has(currentTrack.id) ? 'currentColor' : 'none'}
                  />
                </button>
                <button
                  type="button"
                  className="qd-row-btn"
                  title="加入歌单"
                  onClick={(e) => onOpenAddMenu(e, currentTrack)}
                >
                  <Plus size={15} />
                </button>
              </div>
            </div>

            <div className="qd-now-progress" aria-hidden="true">
              <div className="qd-now-progress-fill" style={{ width: `${progressPct}%` }} />
            </div>
          </div>
        </div>
      )}

      {/* 5. 队列主体：空态引导 / 无搜索结果 / 可拖拽唱片感曲目表 */}
      {playlist.length === 0 ? (
        <div className="qd-empty">
          <div className="qd-empty-emblem">
            <Disc3 size={28} />
          </div>
          <div className="qd-empty-title">播放队列空空如也</div>
          <div className="qd-empty-desc">
            点播任意歌曲都会自动汇聚到这里，随时调整播放顺序或一键插队。
          </div>
          <div className="qd-empty-actions">
            {quickStartFavoriteCount > 0 ? (
              <button
                type="button"
                className="btn-primary sm qd-empty-btn"
                onClick={onQuickPlayFavorites}
              >
                <Play size={13.5} fill="currentColor" />
                <span>播放我喜欢的音乐（{quickStartFavoriteCount} 首）</span>
              </button>
            ) : canQuickStartDiscover ? (
              <button
                type="button"
                className="btn-primary sm qd-empty-btn"
                onClick={onQuickPlayDiscover}
              >
                <Sparkles size={14} />
                <span>随便听听（热歌速听）</span>
              </button>
            ) : null}

            <button
              type="button"
              className={`${quickStartFavoriteCount > 0 || canQuickStartDiscover ? 'btn-soft' : 'btn-primary'} sm qd-empty-btn`}
              onClick={onExploreDiscover}
            >
              <Compass size={14} />
              <span>去发现页探索</span>
            </button>
          </div>
        </div>
      ) : (
        <>
          <div className="qd-list-header">
            <span>{isFiltering ? '筛选结果' : '接下来与全部曲目'}</span>
            {canDrag && <span className="qd-drag-tip">拖动左侧手柄调序</span>}
          </div>

          <div
            ref={listRef}
            className={`qd-list ${dragState?.active ? 'is-dragging' : ''}`}
          >
            {visibleEntries.length === 0 ? (
              <div className="qd-filter-empty">
                <Search size={20} className="muted-icon" />
                <div className="qd-filter-empty-title">未找到匹配的歌曲</div>
                <button
                  type="button"
                  className="btn-soft sm"
                  onClick={() => setFilterText('')}
                >
                  清空筛选条件
                </button>
              </div>
            ) : (
              visibleEntries.map(({ track, originalIndex }, visibleIdx) => {
                const isCur = originalIndex === currentIndex;
                const isFav = favIdSet.has(track.id);
                const isDownloaded = downloadedIds.has(track.id);
                const isUpNext = !isCur && originalIndex === nextLogicalIndex;
                const isDraggingSource =
                  Boolean(dragState?.active) && dragState?.fromIndex === originalIndex;
                const showDropBefore =
                  Boolean(dragState?.active) &&
                  canDrag &&
                  dragState?.dropSlot === originalIndex &&
                  dragState.fromIndex !== originalIndex &&
                  dragState.fromIndex !== originalIndex - 1;
                const showDropAfter =
                  Boolean(dragState?.active) &&
                  canDrag &&
                  visibleIdx === visibleEntries.length - 1 &&
                  dragState?.dropSlot === playlist.length &&
                  dragState.fromIndex !== playlist.length - 1;

                return (
                  <div
                    key={`${track.id}-${originalIndex}`}
                    ref={(node) => {
                      if (node) rowRefs.current.set(originalIndex, node);
                      else rowRefs.current.delete(originalIndex);
                    }}
                    className={[
                      'qd-item',
                      isCur ? 'active' : '',
                      pulseIndex === originalIndex ? 'pulse' : '',
                      isDraggingSource ? 'dragging' : '',
                      showDropBefore ? 'drop-before' : '',
                      showDropAfter ? 'drop-after' : '',
                    ]
                      .filter(Boolean)
                      .join(' ')}
                    onClick={() => {
                      if (isCur) onTogglePlay();
                      else onPlayAt(originalIndex);
                    }}
                  >
                    {canDrag && (
                      <button
                        type="button"
                        className="qd-drag-handle"
                        title="按住上下拖动调序"
                        aria-label={`拖动调整《${track.title}》顺序`}
                        onClick={(e) => e.stopPropagation()}
                        onPointerDown={(e) => handleStartDrag(e, originalIndex)}
                      >
                        <GripVertical size={13.5} />
                      </button>
                    )}

                    <div className="qd-cover">
                      <QueueCover url={track.cover_url} iconSize={16} />
                      <div className={`qd-cover-mask ${isCur && playing ? 'visible' : ''}`}>
                        {isCur && playing ? (
                          <>
                            <span className="qd-eq-resting eq-bars">
                              <i />
                              <i />
                              <i />
                            </span>
                            <Pause size={14} fill="currentColor" className="qd-hover-icon" />
                          </>
                        ) : (
                          <Play size={14} fill="currentColor" style={{ marginLeft: 1 }} />
                        )}
                      </div>
                    </div>

                    <div className="qd-info">
                      <div className="qd-row-title-line">
                        <span className="qd-row-title">{track.title}</span>
                        {isUpNext && <span className="qd-next-pill">下一首</span>}
                      </div>
                      <div className="qd-row-sub-line">
                        <span className={`${qualityInlineClass(track.quality_label)} qd-q-tag`}>
                          {track.quality_label}
                        </span>
                        {isDownloaded && (
                          <span className="qd-dl-badge" title="已下载至本地">
                            <Check size={10.5} strokeWidth={2.7} />
                          </span>
                        )}
                        <ArtistLinks
                          artists={track.artists}
                          onOpenArtist={onOpenArtist}
                          className="qd-artist-text"
                        />
                      </div>
                    </div>

                    <div className="qd-right-slot" onClick={(e) => e.stopPropagation()}>
                      <div className="qd-idle-meta">
                        {isFav && <Heart size={11.5} fill="currentColor" className="qd-idle-fav" />}
                        <span className="mono qd-time">{formatMs(track.duration_ms)}</span>
                      </div>

                      <div className="qd-row-actions">
                        {!isCur && !isImmediateNext(originalIndex) && playlist.length > 1 && (
                          <button
                            type="button"
                            className="qd-row-btn"
                            title="下一首播放"
                            onClick={() => onMoveToNext(originalIndex)}
                          >
                            <ListStart size={14} />
                          </button>
                        )}
                        <button
                          type="button"
                          className={`qd-row-btn ${isFav ? 'faved' : ''}`}
                          title={isFav ? '取消喜欢' : '喜欢'}
                          onClick={() => onToggleFavorite(track)}
                        >
                          <Heart size={14} fill={isFav ? 'currentColor' : 'none'} />
                        </button>
                        <button
                          type="button"
                          className="qd-row-btn"
                          title="加入歌单"
                          onClick={(e) => onOpenAddMenu(e, track)}
                        >
                          <Plus size={14} />
                        </button>
                        <button
                          type="button"
                          className="qd-row-btn danger"
                          title="从队列移除"
                          onClick={() => onRemoveAt(originalIndex)}
                        >
                          <X size={14} />
                        </button>
                      </div>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </>
      )}

      {/* 6. 拖拽中跟随指针的微型浮片（Portal 到 body 避免受毛玻璃/transform 包含块偏移或裁切） */}
      {draggedTrack &&
        dragState?.active &&
        typeof document !== 'undefined' &&
        createPortal(
          <div
            className="qd-drag-ghost"
            style={{
              left: Math.max(16, Math.min(window.innerWidth - 260, dragState.pointerX - 110)),
              top: Math.max(16, Math.min(window.innerHeight - 64, dragState.pointerY - 24)),
            }}
          >
            <div className="qd-ghost-cover">
              <QueueCover url={draggedTrack.cover_url} iconSize={14} />
            </div>
            <div className="qd-ghost-text">
              <div className="qd-ghost-title">{draggedTrack.title}</div>
              <div className="qd-ghost-sub">{draggedTrack.artists}</div>
            </div>
          </div>,
          document.body,
        )}
    </aside>
  );
}
