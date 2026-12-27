/**
 * =============================================================================
 * 用户自有 AI 模型配置弹窗组件（AiConfigModal · BYOK）
 * 职责：
 *   - 提供 DeepSeek / OpenAI / 通义千问 / Kimi / 硅基流动 / 智谱 / Ollama 一键预设；
 *   - 支持 API Key 显隐切换、实时真实握手「测试连接」、保存与一键清除；
 *   - API Key 仅混淆存储于本机，不写入数据库。
 * =============================================================================
 */

import { useEffect, useState } from 'react';
import { CheckCircle2, Eye, EyeOff, Globe, KeyRound, Loader2, Sparkles, Trash2, X } from 'lucide-react';
import { api, ApiError } from '../lib/api';
import {
  AI_PROVIDER_PRESETS,
  clearUserAiConfig,
  saveUserAiConfig,
  type AiProviderPreset,
  type UserAiConfig,
} from '../lib/aiConfig';

interface AiConfigModalProps {
  open: boolean;
  initialConfig: UserAiConfig | null;
  onClose: () => void;
  onSaved: (config: UserAiConfig | null) => void;
}

export function AiConfigModal({ open, initialConfig, onClose, onSaved }: AiConfigModalProps) {
  const [providerId, setProviderId] = useState('deepseek');
  const [baseUrl, setBaseUrl] = useState(AI_PROVIDER_PRESETS[0].baseUrl);
  const [apiKey, setApiKey] = useState('');
  const [model, setModel] = useState(AI_PROVIDER_PRESETS[0].defaultModel);
  const [showKey, setShowKey] = useState(false);

  const [testing, setTesting] = useState(false);
  const [testSuccess, setTestSuccess] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setErrorMsg(null);
    setTestSuccess(null);
    setShowKey(false);
    if (initialConfig) {
      setProviderId(initialConfig.providerId);
      setBaseUrl(initialConfig.baseUrl);
      setApiKey(initialConfig.apiKey);
      setModel(initialConfig.model);
    } else {
      const def = AI_PROVIDER_PRESETS[0];
      setProviderId(def.id);
      setBaseUrl(def.baseUrl);
      setApiKey('');
      setModel(def.defaultModel);
    }
  }, [open, initialConfig]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const activePreset = AI_PROVIDER_PRESETS.find((p) => p.id === providerId);

  const applyPreset = (preset: AiProviderPreset) => {
    setProviderId(preset.id);
    setBaseUrl(preset.baseUrl);
    setModel(preset.defaultModel);
    setErrorMsg(null);
    setTestSuccess(null);
  };

  /** 调用后端真实向所填大模型发起一次轻量握手校验 */
  const handleTest = async () => {
    setErrorMsg(null);
    setTestSuccess(null);
    setTesting(true);
    try {
      const res = await api.ai.testConnection({
        base_url: baseUrl.trim(),
        api_key: apiKey.trim(),
        model: model.trim(),
      });
      if (res.data) {
        setTestSuccess(`连接成功（耗时 ${res.data.latency_ms} ms，模型响应正常）`);
      }
    } catch (err) {
      if (err instanceof ApiError) {
        setErrorMsg(err.message);
      } else {
        setErrorMsg('无法连接到音乐服务，请检查网络后稍后重试');
      }
    } finally {
      setTesting(false);
    }
  };

  const handleSave = (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    const cleanUrl = baseUrl.trim();
    const cleanModel = model.trim();
    const cleanKey = apiKey.trim();

    if (!cleanUrl.startsWith('http://') && !cleanUrl.startsWith('https://')) {
      setErrorMsg('接口地址必须以 http:// 或 https:// 开头');
      return;
    }
    const isLocal =
      cleanUrl.toLowerCase().startsWith('http://127.0.0.1') ||
      cleanUrl.toLowerCase().startsWith('http://localhost');
    if (!cleanKey && !isLocal) {
      setErrorMsg('请填写你的 API Key');
      return;
    }
    if (!cleanModel) {
      setErrorMsg('请填写模型名称');
      return;
    }

    const next: UserAiConfig = {
      providerId,
      baseUrl: cleanUrl,
      apiKey: cleanKey,
      model: cleanModel,
    };
    saveUserAiConfig(next);
    onSaved(next);
    onClose();
  };

  const handleClear = () => {
    clearUserAiConfig();
    onSaved(null);
    onClose();
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="ai-config-modal" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true">
        <button className="modal-close" onClick={onClose} title="关闭 (Esc)">
          <X size={16} />
        </button>

        <div className="auth-header">
          <div className="ai-cfg-badge">
            <Sparkles size={18} />
          </div>
          <div>
            <div className="auth-title">配置 AI 模型接口</div>
            <div className="auth-subtitle">接入任意 OpenAI 兼容大模型，开启真实的流式音乐对话</div>
          </div>
        </div>

        {/* 主流服务商一键预设 */}
        <div className="preset-block">
          <div className="preset-label">选择服务商（可自动填入地址与推荐模型）</div>
          <div className="preset-grid">
            {AI_PROVIDER_PRESETS.map((p) => (
              <button
                key={p.id}
                type="button"
                className={`preset-chip ${providerId === p.id ? 'active' : ''}`}
                onClick={() => applyPreset(p)}
              >
                {p.name}
              </button>
            ))}
          </div>
          {activePreset && <div className="preset-hint">{activePreset.hint}</div>}
        </div>

        <form className="auth-form" onSubmit={handleSave}>
          <label className="auth-field">
            <span>接口地址（Base URL）</span>
            <div className="auth-input-wrap">
              <Globe size={14} className="auth-field-icon" />
              <input
                required
                value={baseUrl}
                onChange={(e) => {
                  setBaseUrl(e.target.value);
                  setTestSuccess(null);
                }}
                placeholder="https://api.deepseek.com/v1"
              />
            </div>
          </label>

          <label className="auth-field">
            <span>API Key（本机加密存储，不会写入数据库）</span>
            <div className="auth-input-wrap">
              <KeyRound size={14} className="auth-field-icon" />
              <input
                type={showKey ? 'text' : 'password'}
                value={apiKey}
                onChange={(e) => {
                  setApiKey(e.target.value);
                  setTestSuccess(null);
                }}
                placeholder={activePreset?.needsKey === false ? '本机 Ollama 可留空' : '粘贴你的 sk-... 密钥'}
              />
              <button
                type="button"
                className="auth-eye-btn"
                onClick={() => setShowKey((v) => !v)}
                tabIndex={-1}
                title={showKey ? '隐藏' : '显示'}
              >
                {showKey ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
            </div>
          </label>

          <label className="auth-field">
            <span>模型名称（Model）</span>
            <div className="auth-input-wrap">
              <Sparkles size={14} className="auth-field-icon" />
              <input
                required
                value={model}
                onChange={(e) => {
                  setModel(e.target.value);
                  setTestSuccess(null);
                }}
                placeholder="例如 deepseek-chat / gpt-4o-mini / qwen-plus"
              />
            </div>
          </label>

          {testSuccess && (
            <div className="ai-test-ok">
              <CheckCircle2 size={15} />
              <span>{testSuccess}</span>
            </div>
          )}

          {errorMsg && <div className="auth-error">{errorMsg}</div>}

          <div className="ai-cfg-actions">
            <button
              type="button"
              className="btn-soft lg"
              disabled={testing}
              onClick={handleTest}
            >
              {testing && <Loader2 size={14} className="spin" />}
              测试连接
            </button>

            <div style={{ display: 'flex', gap: 8, marginLeft: 'auto' }}>
              {initialConfig && (
                <button
                  type="button"
                  className="btn-soft lg danger-soft"
                  onClick={handleClear}
                  title="清除本机保存的 API 配置"
                >
                  <Trash2 size={14} />
                  清除
                </button>
              )}
              <button type="submit" className="btn-primary lg">
                保存并启用
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  );
}
