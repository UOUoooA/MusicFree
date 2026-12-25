/**
 * =============================================================================
 * MusicFree 碳黑精密登录 / 注册弹窗组件（AuthModal）
 * 职责：
 *   - 支持「账号登录」与「创建账号」平滑切换；
 *   - 完整实现「记住账号与密码」功能：打开弹窗自动回填、支持密码显隐切换、
 *     取消勾选立即擦除本机凭据；
 *   - 精准透出后端业务错误码（40102 账密错误 / 40901 账号冲突 / 42901 限流提示）。
 * =============================================================================
 */

import { useEffect, useState } from 'react';
import { Check, Eye, EyeOff, Loader2, Lock, Mail, User, X } from 'lucide-react';
import { api, ApiError, type UserProfile } from '../lib/api';
import {
  clearRememberedCredentials,
  loadRememberedCredentials,
  saveRememberedCredentials,
} from '../lib/remember';

interface AuthModalProps {
  open: boolean;
  onClose: () => void;
  onSuccess: (user: UserProfile, isRegister: boolean) => void;
}

export function AuthModal({ open, onClose, onSuccess }: AuthModalProps) {
  const [mode, setMode] = useState<'login' | 'register'>('login');
  const [account, setAccount] = useState('');
  const [username, setUsername] = useState('');
  const [email, setEmail] = useState('');
  const [nickname, setNickname] = useState('');
  const [password, setPassword] = useState('');
  const [rememberMe, setRememberMe] = useState(true);
  const [showPassword, setShowPassword] = useState(false);
  const [loading, setLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // 每次打开弹窗时，自动检测并回填本机已记住的登录凭据
  useEffect(() => {
    if (!open) return;
    setErrorMsg(null);
    setShowPassword(false);
    const saved = loadRememberedCredentials();
    if (saved) {
      setAccount(saved.account);
      setPassword(saved.password);
      setRememberMe(true);
    }
  }, [open]);

  // ESC 快捷键关闭弹窗，贴合桌面端原生交互习惯
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  /** 切换记住密码开关：取消勾选时立即清理本地存储的凭据 */
  const handleToggleRemember = () => {
    setRememberMe((prev) => {
      const next = !prev;
      if (!next) {
        clearRememberedCredentials();
      }
      return next;
    });
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setLoading(true);
    try {
      if (mode === 'login') {
        const cleanAccount = account.trim();
        const res = await api.auth.login({ account: cleanAccount, password });
        if (res.data) {
          if (rememberMe) {
            saveRememberedCredentials(cleanAccount, password);
          } else {
            clearRememberedCredentials();
          }
          onSuccess(res.data.user, false);
          onClose();
        }
      } else {
        const cleanUsername = username.trim();
        const res = await api.auth.register({
          username: cleanUsername,
          email: email.trim(),
          password,
          nickname: nickname.trim() || undefined,
        });
        if (res.data) {
          if (rememberMe) {
            saveRememberedCredentials(cleanUsername, password);
          } else {
            clearRememberedCredentials();
          }
          onSuccess(res.data.user, true);
          onClose();
        }
      }
    } catch (err) {
      if (err instanceof ApiError) {
        setErrorMsg(`[${err.code}] ${err.message}`);
      } else {
        setErrorMsg('无法连接到 Rust 后端服务，请确认 musicfree-server 正在运行');
      }
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="auth-modal" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true">
        <button className="modal-close" onClick={onClose} title="关闭 (Esc)">
          <X size={15} />
        </button>

        {/* 极简品牌页眉 */}
        <div className="auth-header">
          <div className="auth-mark">
            <svg width="36" height="36" viewBox="0 0 32 32" fill="none" aria-hidden="true">
              <defs>
                <linearGradient id="mfGoldAuth" x1="2" y1="2" x2="30" y2="30" gradientUnits="userSpaceOnUse">
                  <stop offset="0%" stopColor="#f3c567" />
                  <stop offset="100%" stopColor="#c98b24" />
                </linearGradient>
              </defs>
              <rect width="32" height="32" rx="9" fill="url(#mfGoldAuth)" />
              <rect x="7.5" y="13.5" width="3" height="9" rx="1.5" fill="#111115" />
              <rect x="12.5" y="8.5" width="3" height="15" rx="1.5" fill="#111115" />
              <rect x="17.5" y="11" width="3" height="12.5" rx="1.5" fill="#111115" />
              <rect x="22.5" y="15" width="3" height="7.5" rx="1.5" fill="#111115" />
            </svg>
          </div>
          <div>
            <div className="auth-title">{mode === 'login' ? '欢迎回到 MusicFree' : '创建 MusicFree ID'}</div>
            <div className="auth-subtitle">歌单云端同步 · 跨设备无损收藏 · 私人听歌档案</div>
          </div>
        </div>

        {/* 冷静克制的双模式切换条 */}
        <div className="auth-tabs">
          <button
            type="button"
            className={`auth-tab ${mode === 'login' ? 'active' : ''}`}
            onClick={() => {
              setMode('login');
              setErrorMsg(null);
            }}
          >
            登录
          </button>
          <button
            type="button"
            className={`auth-tab ${mode === 'register' ? 'active' : ''}`}
            onClick={() => {
              setMode('register');
              setErrorMsg(null);
              // 切到注册时清空预填的旧密码，避免误用
              setPassword('');
            }}
          >
            注册账号
          </button>
        </div>

        <form className="auth-form" onSubmit={handleSubmit}>
          {mode === 'login' ? (
            <label className="auth-field">
              <span>账号</span>
              <div className="auth-input-wrap">
                <User size={14} className="auth-field-icon" />
                <input
                  required
                  autoFocus
                  value={account}
                  onChange={(e) => setAccount(e.target.value)}
                  placeholder="用户名或邮箱地址"
                />
              </div>
            </label>
          ) : (
            <>
              <div className="auth-row-2">
                <label className="auth-field">
                  <span>用户名</span>
                  <div className="auth-input-wrap">
                    <User size={14} className="auth-field-icon" />
                    <input
                      required
                      minLength={3}
                      maxLength={32}
                      value={username}
                      onChange={(e) => setUsername(e.target.value)}
                      placeholder="3~32 位字母/数字"
                    />
                  </div>
                </label>

                <label className="auth-field">
                  <span>昵称（选填）</span>
                  <div className="auth-input-wrap">
                    <input
                      value={nickname}
                      onChange={(e) => setNickname(e.target.value)}
                      placeholder="展示名称"
                    />
                  </div>
                </label>
              </div>

              <label className="auth-field">
                <span>邮箱</span>
                <div className="auth-input-wrap">
                  <Mail size={14} className="auth-field-icon" />
                  <input
                    required
                    type="email"
                    value={email}
                    onChange={(e) => setEmail(e.target.value)}
                    placeholder="name@example.com"
                  />
                </div>
              </label>
            </>
          )}

          <label className="auth-field">
            <span>密码</span>
            <div className="auth-input-wrap">
              <Lock size={14} className="auth-field-icon" />
              <input
                required
                type={showPassword ? 'text' : 'password'}
                minLength={6}
                maxLength={72}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="至少 6 位字符"
              />
              <button
                type="button"
                className="auth-eye-btn"
                onClick={() => setShowPassword((v) => !v)}
                title={showPassword ? '隐藏密码' : '显示密码'}
                tabIndex={-1}
              >
                {showPassword ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
            </div>
          </label>

          {/* 记住密码与本地加密提示行 */}
          <div className="auth-options-row">
            <button
              type="button"
              role="checkbox"
              aria-checked={rememberMe}
              className={`remember-toggle ${rememberMe ? 'checked' : ''}`}
              onClick={handleToggleRemember}
            >
              <span className="remember-box">{rememberMe && <Check size={11} strokeWidth={3} />}</span>
              <span>记住账号与密码</span>
            </button>
            <span className="auth-option-hint">{rememberMe ? '仅安全保存于本机' : '退出后不保留密码'}</span>
          </div>

          {errorMsg && <div className="auth-error">{errorMsg}</div>}

          <button type="submit" className="btn-primary auth-submit-btn" disabled={loading}>
            {loading && <Loader2 size={14} className="spin" />}
            {mode === 'login' ? '继续登录' : '完成注册并登录'}
          </button>
        </form>

        <div className="auth-foot">双 Token 会话自动保活 · 游客模式同样支持四源无损试听</div>
      </div>
    </div>
  );
}
