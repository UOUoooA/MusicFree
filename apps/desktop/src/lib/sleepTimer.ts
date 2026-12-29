/**
 * =============================================================================
 * 睡眠定时（定时停止播放）纯逻辑与本机持久化模块（sleepTimer.ts）
 * 职责：
 *   1. 定义睡眠定时状态机（关闭 / 倒计时 / 播完当前歌曲后停止）；
 *   2. 提供预设与自定义分钟（1～480 整数）严格校验；
 *   3. 基于墙钟截止时间戳计算剩余时间、格式化展示与最后 5 秒线性音量淡出增益；
 *   4. 封装本机 localStorage 容错持久化，支持刷新/重启恢复未过期倒计时与清理过期数据。
 * =============================================================================
 */

export type SleepTimerMode = 'off' | 'countdown' | 'end-of-track';

export interface SleepTimerState {
  mode: SleepTimerMode;
  endsAtMs: number | null;
  finishCurrentTrack: boolean;
  waitingTrackEnd: boolean;
  customMinutes: number;
  preferFinishCurrentTrack: boolean;
}

export interface StartCountdownOptions {
  minutes: number;
  finishCurrentTrack: boolean;
  saveAsCustom?: boolean;
  nowMs?: number;
}

const STORAGE_KEY = 'musicfree.sleep_timer.v1';
const DEFAULT_CUSTOM_MINUTES = 30;

export const SLEEP_TIMER_PRESET_MINUTES = [15, 30, 45, 60] as const;
export const SLEEP_TIMER_MIN_MINUTES = 1;
export const SLEEP_TIMER_MAX_MINUTES = 480;
export const SLEEP_TIMER_EXTEND_MINUTES = 10;
export const SLEEP_TIMER_FADE_MS = 5000;

function createDefaultState(): SleepTimerState {
  return {
    mode: 'off',
    endsAtMs: null,
    finishCurrentTrack: false,
    waitingTrackEnd: false,
    customMinutes: DEFAULT_CUSTOM_MINUTES,
    preferFinishCurrentTrack: false,
  };
}

function isValidMinutes(val: unknown): val is number {
  return (
    typeof val === 'number' &&
    Number.isSafeInteger(val) &&
    val >= SLEEP_TIMER_MIN_MINUTES &&
    val <= SLEEP_TIMER_MAX_MINUTES
  );
}

function readStoredRecord(): Record<string, unknown> | null {
  try {
    if (typeof window === 'undefined' || !window.localStorage) return null;
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return null;
    return parsed as Record<string, unknown>;
  } catch {
    return null;
  }
}

/** 持久化睡眠定时状态与用户偏好至本机 localStorage */
export function saveSleepTimerState(state: SleepTimerState): void {
  try {
    if (typeof window === 'undefined' || !window.localStorage) return;
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    /* 隐私模式或存储受限时静默降级为内存态 */
  }
}

function resetCorruptStorageIfPresent(fallback: SleepTimerState): void {
  try {
    if (typeof window !== 'undefined' && window.localStorage?.getItem(STORAGE_KEY)) {
      saveSleepTimerState(fallback);
    }
  } catch {
    /* 忽略存储访问异常 */
  }
}

function isActiveStoredCountdown(rec: Record<string, unknown>, nowMs: number): boolean {
  return (
    rec.mode === 'countdown' &&
    typeof rec.endsAtMs === 'number' &&
    Number.isFinite(rec.endsAtMs) &&
    rec.endsAtMs > nowMs
  );
}

/** 从本机 localStorage 加载并校正在运行中的睡眠定时（过期或损坏自动静默清理） */
export function loadSleepTimerState(nowMs = Date.now()): SleepTimerState {
  const rec = readStoredRecord();
  if (!rec) {
    const fallback = createDefaultState();
    resetCorruptStorageIfPresent(fallback);
    return fallback;
  }

  const customMinutes = isValidMinutes(rec.customMinutes) ? rec.customMinutes : DEFAULT_CUSTOM_MINUTES;
  const preferFinish = typeof rec.preferFinishCurrentTrack === 'boolean' ? rec.preferFinishCurrentTrack : false;

  if (isActiveStoredCountdown(rec, nowMs)) {
    const finishCurrentTrack =
      typeof rec.finishCurrentTrack === 'boolean' ? rec.finishCurrentTrack : preferFinish;
    return {
      mode: 'countdown',
      endsAtMs: rec.endsAtMs as number,
      finishCurrentTrack,
      waitingTrackEnd: false,
      customMinutes,
      preferFinishCurrentTrack: preferFinish,
    };
  }

  const cleaned: SleepTimerState = {
    mode: 'off',
    endsAtMs: null,
    finishCurrentTrack: preferFinish,
    waitingTrackEnd: false,
    customMinutes,
    preferFinishCurrentTrack: preferFinish,
  };
  if (rec.mode !== 'off') {
    saveSleepTimerState(cleaned);
  }
  return cleaned;
}

/** 严格解析自定义分钟输入（仅允许 1～480 之间的整数） */
export function parseCustomMinutes(raw: string): number | null {
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const num = Number(trimmed);
  return isValidMinutes(num) ? num : null;
}

/** 生成开启倒计时后的新状态 */
export function createCountdownState(prev: SleepTimerState, options: StartCountdownOptions): SleepTimerState {
  const nowMs = options.nowMs ?? Date.now();
  return {
    mode: 'countdown',
    endsAtMs: nowMs + options.minutes * 60_000,
    finishCurrentTrack: options.finishCurrentTrack,
    waitingTrackEnd: false,
    customMinutes: options.saveAsCustom ? options.minutes : prev.customMinutes,
    preferFinishCurrentTrack: options.finishCurrentTrack,
  };
}

/** 生成「播完当前歌曲后停止」的新状态 */
export function createEndOfTrackState(prev: SleepTimerState): SleepTimerState {
  return {
    ...prev,
    mode: 'end-of-track',
    endsAtMs: null,
    waitingTrackEnd: false,
  };
}

/** 取消定时并保留用户偏好 */
export function clearSleepTimerState(prev: SleepTimerState): SleepTimerState {
  return {
    ...prev,
    mode: 'off',
    endsAtMs: null,
    finishCurrentTrack: prev.preferFinishCurrentTrack,
    waitingTrackEnd: false,
  };
}

/** 延长当前倒计时（若已进入等待本曲结束态则同步恢复倒计时） */
export function extendSleepTimerState(
  prev: SleepTimerState,
  addMinutes: number,
  nowMs = Date.now(),
): SleepTimerState {
  if (prev.mode !== 'countdown') return prev;
  const base = Math.max(prev.endsAtMs ?? nowMs, nowMs);
  return {
    ...prev,
    endsAtMs: base + addMinutes * 60_000,
    waitingTrackEnd: false,
  };
}

/** 切换「到点时等当前歌曲播完再暂停」偏好与当前运行开关 */
export function updateFinishTrackOption(prev: SleepTimerState, checked: boolean): SleepTimerState {
  return {
    ...prev,
    finishCurrentTrack: checked,
    preferFinishCurrentTrack: checked,
  };
}

/** 计算倒计时剩余毫秒数（非倒计时或已转入等待本曲结束时返回 0） */
export function getRemainingMs(state: SleepTimerState, nowMs: number): number {
  if (state.mode !== 'countdown' || state.waitingTrackEnd || state.endsAtMs === null) {
    return 0;
  }
  return Math.max(0, state.endsAtMs - nowMs);
}

/** 将剩余毫秒格式化为 MM:SS（1 小时及以上为 H:MM:SS） */
export function formatSleepRemaining(remainingMs: number): string {
  const totalSec = Math.max(0, Math.ceil(remainingMs / 1000));
  const hours = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return hours > 0 ? `${hours}:${pad(mins)}:${pad(secs)}` : `${pad(mins)}:${pad(secs)}`;
}

/** 计算最后 5 秒线性音量淡出系数（取值区间 [0, 1]） */
export function computeFadeGain(remainingMs: number): number {
  if (remainingMs >= SLEEP_TIMER_FADE_MS) return 1;
  if (remainingMs <= 0) return 0;
  return remainingMs / SLEEP_TIMER_FADE_MS;
}

/** 判断当前曲目自然播放结束时是否应直接暂停而不自动切歌 */
export function shouldStopOnTrackEnd(state: SleepTimerState): boolean {
  return state.mode === 'end-of-track' || (state.mode === 'countdown' && state.waitingTrackEnd);
}
