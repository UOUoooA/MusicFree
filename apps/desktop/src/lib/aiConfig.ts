/**
 * =============================================================================
 * 用户自有 AI 模型配置管理模块（BYOK · aiConfig.ts）
 * 职责：
 *   - 提供 DeepSeek / OpenAI / 通义千问 / Kimi / 硅基流动 / 智谱 GLM / 本地 Ollama
 *     等主流 OpenAI 兼容接口的一键预设；
 *   - 将用户填写的接口地址、API Key 与模型名称混淆保存于本机 localStorage，
 *     绝不上传至服务端数据库，清除时彻底擦除。
 * =============================================================================
 */

export interface AiProviderPreset {
  id: string;
  name: string;
  baseUrl: string;
  defaultModel: string;
  needsKey: boolean;
  hint: string;
}

export interface UserAiConfig {
  providerId: string;
  baseUrl: string;
  apiKey: string;
  model: string;
}

/** 常用 OpenAI 兼容模型服务商预设清单 */
export const AI_PROVIDER_PRESETS: AiProviderPreset[] = [
  {
    id: 'deepseek',
    name: 'DeepSeek',
    baseUrl: 'https://api.deepseek.com/v1',
    defaultModel: 'deepseek-chat',
    needsKey: true,
    hint: '性价比极高，中文乐评与曲风理解出色',
  },
  {
    id: 'openai',
    name: 'OpenAI',
    baseUrl: 'https://api.openai.com/v1',
    defaultModel: 'gpt-4o-mini',
    needsKey: true,
    hint: '欧美与全球音乐曲库知识极其丰富',
  },
  {
    id: 'qwen',
    name: '通义千问',
    baseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    defaultModel: 'qwen-plus',
    needsKey: true,
    hint: '国内直连稳定，华语与说唱流派熟悉度高',
  },
  {
    id: 'moonshot',
    name: 'Kimi',
    baseUrl: 'https://api.moonshot.cn/v1',
    defaultModel: 'moonshot-v1-8k',
    needsKey: true,
    hint: '中文语感自然细腻，适合长对话聊音乐',
  },
  {
    id: 'siliconflow',
    name: '硅基流动',
    baseUrl: 'https://api.siliconflow.cn/v1',
    defaultModel: 'deepseek-ai/DeepSeek-V3',
    needsKey: true,
    hint: '聚合多家开源大模型，国内高速访问',
  },
  {
    id: 'zhipu',
    name: '智谱 GLM',
    baseUrl: 'https://open.bigmodel.cn/api/paas/v4',
    defaultModel: 'glm-4-flash',
    needsKey: true,
    hint: '支持免费轻量模型，快速上手体验',
  },
  {
    id: 'ollama',
    name: 'Ollama / 自定义',
    baseUrl: 'http://127.0.0.1:11434/v1',
    defaultModel: 'qwen2.5:7b',
    needsKey: false,
    hint: '支持本机离线模型或任意 OpenAI 兼容中转站',
  },
];

const AI_CONFIG_STORAGE_KEY = 'musicfree.ai.byok.v1';
const OBFUSCATION_SEED = 'MF-BYOK-Local-LLM-Key-Vault#2026';

function encodeConfig(plain: string): string {
  const bytes = new TextEncoder().encode(plain);
  const seed = new TextEncoder().encode(OBFUSCATION_SEED);
  const out = new Uint8Array(bytes.length);
  for (let i = 0; i < bytes.length; i += 1) {
    out[i] = bytes[i] ^ seed[i % seed.length] ^ ((i * 29) & 0xff);
  }
  let bin = '';
  for (let i = 0; i < out.length; i += 1) {
    bin += String.fromCharCode(out[i]);
  }
  return btoa(bin);
}

function decodeConfig(encoded: string): string {
  const bin = atob(encoded);
  const bytes = new Uint8Array(bin.length);
  const seed = new TextEncoder().encode(OBFUSCATION_SEED);
  for (let i = 0; i < bin.length; i += 1) {
    bytes[i] = bin.charCodeAt(i) ^ seed[i % seed.length] ^ ((i * 29) & 0xff);
  }
  return new TextDecoder().decode(bytes);
}

/** 读取本机保存的用户 AI 配置（损坏或未配置返回 null） */
export function loadUserAiConfig(): UserAiConfig | null {
  try {
    const raw = localStorage.getItem(AI_CONFIG_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(decodeConfig(raw)) as Partial<UserAiConfig>;
    if (typeof parsed.baseUrl === 'string' && typeof parsed.model === 'string') {
      return {
        providerId: typeof parsed.providerId === 'string' ? parsed.providerId : 'custom',
        baseUrl: parsed.baseUrl.trim(),
        apiKey: typeof parsed.apiKey === 'string' ? parsed.apiKey.trim() : '',
        model: parsed.model.trim(),
      };
    }
    return null;
  } catch {
    localStorage.removeItem(AI_CONFIG_STORAGE_KEY);
    return null;
  }
}

/** 判断本地配置是否有效可用 */
export function isUserAiConfigReady(cfg: UserAiConfig | null): boolean {
  if (!cfg || !cfg.baseUrl.trim() || !cfg.model.trim()) return false;
  const lower = cfg.baseUrl.trim().toLowerCase();
  const isLocal =
    lower.startsWith('http://127.0.0.1') ||
    lower.startsWith('http://localhost') ||
    lower.startsWith('http://[::1]');
  return isLocal || cfg.apiKey.trim().length > 0;
}

/** 将用户 AI 配置混淆保存至本机 */
export function saveUserAiConfig(cfg: UserAiConfig): void {
  const clean: UserAiConfig = {
    providerId: cfg.providerId || 'custom',
    baseUrl: cfg.baseUrl.trim(),
    apiKey: cfg.apiKey.trim(),
    model: cfg.model.trim(),
  };
  localStorage.setItem(AI_CONFIG_STORAGE_KEY, encodeConfig(JSON.stringify(clean)));
}

/** 清除本机保存的用户 AI 配置 */
export function clearUserAiConfig(): void {
  localStorage.removeItem(AI_CONFIG_STORAGE_KEY);
}

/** 根据 providerId 查找展示名称 */
export function getProviderDisplayName(providerId: string): string {
  return AI_PROVIDER_PRESETS.find((p) => p.id === providerId)?.name || '自定义模型';
}
