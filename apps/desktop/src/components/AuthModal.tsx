/**
 * =============================================================================
 * 曜石毛玻璃登录 / 注册弹窗组件（AuthModal）
 * 职责：
 *   - 支持登录（邮箱或用户名 + 密码）与新账号注册双模式切换；
 *   - 展示清晰的前端格式提示与后端业务错误（如 40901 冲突、40102 账密错误、42901 限流）；
 *   - 登录/注册成功后回调父组件刷新用户资料、歌单与听歌洞察。
 * =============================================================================
 */

import { useState } from 'react';
import { AudioWaveform, Loader2, Lock, Mail, ShieldCheck, User, X } from 'lucide-react';
import { api, ApiError, type UserProfile } from '../lib/api';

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
  const [loading, setLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  if (!open) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setLoading(true);
    try {
      if (mode === 'login') {
        const res = await api.auth.login({ account: account.trim(), password });
        if (res.data) {
          onSuccess(res.data.user, false);
          onClose();
        }
      } else {
        const res = await api.auth.register({
          username: username.trim(),
          email: email.trim(),
          password,
          nickname: nickname.trim() || undefined,
        });
        if (res.data) {
          onSuccess(res.data.user, true);
          onClose();
        }
      }
    } catch (err) {
      if (err instanceof ApiError) {
        setErrorMsg(`[${err.code}] ${err.message}`);
      } else {
        setErrorMsg('无法连接到 Rust 后端服务，请检查服务是否运行');
      }
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="auth-modal" onClick={(e) => e.stopPropagation()}>
        <button className="modal-close" onClick={onClose} title="关闭">
          <X size={16} />
        </button>

        <div className="auth-header">
          <div className="tb-logo" style={{ width: 36, height: 36, borderRadius: 11 }}>
            <AudioWaveform size={19} />
          </div>
          <div>
            <div style={{ fontSize: 17, fontWeight: 750 }}>MusicFree Account</div>
            <div style={{ fontSize: 12, color: 'var(--text-2)', marginTop: 2 }}>
              Argon2id + 双 Token 云端同步身份认证
            </div>
          </div>
        </div>

        {/* 登录 / 注册分段切换 */}
        <div className="auth-tabs">
          <button
            type="button"
            className={`auth-tab ${mode === 'login' ? 'active' : ''}`}
            onClick={() => {
              setMode('login');
              setErrorMsg(null);
            }}
          >
            账号登录
          </button>
          <button
            type="button"
            className={`auth-tab ${mode === 'register' ? 'active' : ''}`}
            onClick={() => {
              setMode('register');
              setErrorMsg(null);
            }}
          >
            注册新账号
          </button>
        </div>

        <form className="auth-form" onSubmit={handleSubmit}>
          {mode === 'login' ? (
            <label className="auth-field">
              <span>邮箱或用户名</span>
              <div className="auth-input-wrap">
                <User size={15} color="#64748b" />
                <input
                  required
                  value={account}
                  onChange={(e) => setAccount(e.target.value)}
                  placeholder="例如 alice_dev 或 alice@musicfree.dev"
                />
              </div>
            </label>
          ) : (
            <>
              <label className="auth-field">
                <span>用户名（3~32 位字母/数字/下划线）</span>
                <div className="auth-input-wrap">
                  <User size={15} color="#64748b" />
                  <input
                    required
                    minLength={3}
                    maxLength={32}
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    placeholder="例如 mhc_studio"
                  />
                </div>
              </label>

              <label className="auth-field">
                <span>邮箱地址</span>
                <div className="auth-input-wrap">
                  <Mail size={15} color="#64748b" />
                  <input
                    required
                    type="email"
                    value={email}
                    onChange={(e) => setEmail(e.target.value)}
                    placeholder="you@example.com"
                  />
                </div>
              </label>

              <label className="auth-field">
                <span>显示昵称（选填）</span>
                <div className="auth-input-wrap">
                  <ShieldCheck size={15} color="#64748b" />
                  <input
                    value={nickname}
                    onChange={(e) => setNickname(e.target.value)}
                    placeholder="留空则默认使用用户名"
                  />
                </div>
              </label>
            </>
          )}

          <label className="auth-field">
            <span>密码（至少 6 位）</span>
            <div className="auth-input-wrap">
              <Lock size={15} color="#64748b" />
              <input
                required
                type="password"
                minLength={6}
                maxLength={72}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="输入安全密码..."
              />
            </div>
          </label>

          {errorMsg && <div className="auth-error">{errorMsg}</div>}

          <button className="btn-glow" style={{ width: '100%', justifyContent: 'center', marginTop: 4 }} disabled={loading}>
            {loading && <Loader2 size={15} className="spin" />}
            {mode === 'login' ? '立即登录' : '创建账号并开启云同步'}
          </button>
        </form>

        <div className="auth-foot">
          不登录也可继续作为游客免费搜歌与试听；登录后解锁多端歌单、播放历史沉淀与个人听歌统计。
        </div>
      </div>
    </div>
  );
}
