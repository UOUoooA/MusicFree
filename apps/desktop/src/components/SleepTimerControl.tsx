/**
 * =============================================================================
 * 底部播放控制栏「睡眠定时」入口按钮与配置浮层（SleepTimerControl.tsx）
 * 职责：
 *   1. 在底栏右侧展示睡眠定时图标与实时剩余倒计时 /「本曲止」徽标；
 *   2. 向上弹出曜石暗黑风格配置浮层，支持预设时长、自定义分钟校验、等本曲播完选项、
 *      独立「播完当前歌曲后停止」、运行态「+10 分钟」延长与「取消定时」；
 *   3. 支持点击浮层外区域自动收起，不调用任何网络接口，零外部依赖。
 * =============================================================================
 */

import { useEffect, useRef, useState } from 'react';
import { Check, Disc3, Plus, Timer, X } from 'lucide-react';
import {
  formatSleepRemaining,
  parseCustomMinutes,
  shouldStopOnTrackEnd,
  SLEEP_TIMER_EXTEND_MINUTES,
  SLEEP_TIMER_MAX_MINUTES,
  SLEEP_TIMER_MIN_MINUTES,
  SLEEP_TIMER_PRESET_MINUTES,
  type SleepTimerState,
} from '../lib/sleepTimer';

export interface SleepTimerControlProps {
  open: boolean;
  state: SleepTimerState;
  remainingMs: number;
  hasPlayingTrack: boolean;
  onToggleOpen: () => void;
  onClose: () => void;
  onStartCountdown: (minutes: number, saveAsCustom: boolean) => void;
  onStartEndOfTrack: () => void;
  onToggleFinishCurrentTrack: (checked: boolean) => void;
  onExtend: () => void;
  onCancel: () => void;
}

function getStatusBadgeText(state: SleepTimerState, remainingMs: number): string {
  if (state.mode === 'off') return '未开启';
  if (shouldStopOnTrackEnd(state)) return '播完当前歌曲暂停';
  return `剩余 ${formatSleepRemaining(remainingMs)}`;
}

function getActiveSummary(state: SleepTimerState): string {
  if (state.mode === 'end-of-track') return '当前歌曲播完后自动暂停播放';
  if (state.waitingTrackEnd) return '倒计时已到，等待当前歌曲播完后暂停';
  return state.finishCurrentTrack
    ? '倒计时结束后等待当前歌曲播完暂停'
    : '到期前 5 秒音量平滑淡出并自动暂停';
}

function ActiveTimerBanner(props: {
  state: SleepTimerState;
  onExtend: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="st-active-box">
      <div className="st-active-desc">{getActiveSummary(props.state)}</div>
      <div className="st-active-actions">
        {props.state.mode === 'countdown' && (
          <button type="button" className="st-action-btn" onClick={props.onExtend}>
            <Plus size={13} />
            <span>+{SLEEP_TIMER_EXTEND_MINUTES} 分钟</span>
          </button>
        )}
        <button type="button" className="st-action-btn danger" onClick={props.onCancel}>
          取消定时
        </button>
      </div>
    </div>
  );
}

function EndOfTrackAction(props: {
  active: boolean;
  hasPlayingTrack: boolean;
  onClick: () => void;
}) {
  const hint = props.hasPlayingTrack ? '立即生效' : '需先播放';
  return (
    <button
      type="button"
      className={`st-end-track-btn ${props.active ? 'active' : ''}`}
      onClick={props.onClick}
    >
      <span className="st-end-track-left">
        <Disc3 size={14} />
        <span>播完当前歌曲后停止</span>
      </span>
      {props.active ? <Check size={14} /> : <span className="st-end-track-hint">{hint}</span>}
    </button>
  );
}

function SleepTimerPopover(props: SleepTimerControlProps) {
  const { state, remainingMs, hasPlayingTrack } = props;
  const [customDraft, setCustomDraft] = useState(String(state.customMinutes));
  const [inputError, setInputError] = useState<string | null>(null);
  const isActive = state.mode !== 'off';

  useEffect(() => {
    setCustomDraft(String(state.customMinutes));
    setInputError(null);
  }, [state.customMinutes]);

  const handleCustomSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const parsed = parseCustomMinutes(customDraft);
    if (parsed === null) {
      setInputError(`请输入 ${SLEEP_TIMER_MIN_MINUTES}～${SLEEP_TIMER_MAX_MINUTES} 之间的整数分钟数`);
      return;
    }
    setInputError(null);
    props.onStartCountdown(parsed, true);
  };

  return (
    <div className="sleep-timer-popover" role="dialog" aria-label="睡眠定时设置">
      <div className="st-head">
        <div className="st-head-title">
          <Timer size={15} />
          <span>睡眠定时</span>
          <span className={`st-status-pill ${isActive ? 'active' : ''}`}>
            {getStatusBadgeText(state, remainingMs)}
          </span>
        </div>
        <button type="button" className="st-close-btn" onClick={props.onClose} title="收起 (Esc)">
          <X size={14} />
        </button>
      </div>

      {isActive && (
        <ActiveTimerBanner state={state} onExtend={props.onExtend} onCancel={props.onCancel} />
      )}

      <div className="st-section-label">快捷倒计时</div>
      <div className="st-preset-grid">
        {SLEEP_TIMER_PRESET_MINUTES.map((mins) => (
          <button
            key={mins}
            type="button"
            className="st-preset-btn"
            onClick={() => {
              setInputError(null);
              props.onStartCountdown(mins, false);
            }}
          >
            <span className="mono">{mins}</span>
            <span>分钟</span>
          </button>
        ))}
      </div>

      <form className="st-custom-form" onSubmit={handleCustomSubmit}>
        <div className="st-custom-input-wrap">
          <input
            type="text"
            inputMode="numeric"
            className="st-custom-input mono"
            value={customDraft}
            onChange={(e) => {
              setCustomDraft(e.target.value);
              setInputError(null);
            }}
            placeholder={`${SLEEP_TIMER_MIN_MINUTES}-${SLEEP_TIMER_MAX_MINUTES}`}
            aria-label="自定义倒计时分钟数"
          />
          <span className="st-custom-unit">分钟</span>
        </div>
        <button type="submit" className="st-start-btn">
          开始
        </button>
      </form>
      {inputError && <div className="st-error-msg">{inputError}</div>}

      <label className="st-check-row">
        <input
          type="checkbox"
          checked={state.preferFinishCurrentTrack}
          onChange={(e) => props.onToggleFinishCurrentTrack(e.target.checked)}
        />
        <span>到点时等当前歌曲播完再暂停</span>
      </label>

      <div className="st-divider" />

      <EndOfTrackAction
        active={state.mode === 'end-of-track'}
        hasPlayingTrack={hasPlayingTrack}
        onClick={props.onStartEndOfTrack}
      />
    </div>
  );
}

export function SleepTimerControl(props: SleepTimerControlProps) {
  const { open, state, remainingMs, onClose } = props;
  const containerRef = useRef<HTMLDivElement | null>(null);
  const isActive = state.mode !== 'off';
  const stopOnEnd = shouldStopOnTrackEnd(state);
  const buttonTitle = isActive ? `睡眠定时：${getStatusBadgeText(state, remainingMs)}` : '睡眠定时';

  useEffect(() => {
    if (!open) return undefined;
    const onPointerDown = (ev: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(ev.target as Node)) {
        onClose();
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    return () => document.removeEventListener('mousedown', onPointerDown);
  }, [open, onClose]);

  return (
    <div className="sleep-timer-wrap" ref={containerRef}>
      <button
        type="button"
        className={`sleep-timer-btn ${isActive ? 'running' : ''} ${open ? 'open' : ''}`}
        onClick={props.onToggleOpen}
        title={buttonTitle}
        aria-expanded={open}
        aria-label="睡眠定时"
      >
        <Timer size={16} />
        {isActive && (
          <span className={stopOnEnd ? 'sleep-timer-tag' : 'mono sleep-timer-clock'}>
            {stopOnEnd ? '本曲止' : formatSleepRemaining(remainingMs)}
          </span>
        )}
      </button>

      {open && <SleepTimerPopover {...props} />}
    </div>
  );
}
