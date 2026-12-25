/**
 * =============================================================================
 * 本地「记住账号与密码」凭据管理模块（remember.ts）
 * 职责：
 *   - 当用户在登录/注册弹窗勾选「记住账号与密码」时，在本机持久化账号与密码；
 *   - 下次打开登录框自动回填，支持用户取消勾选时立刻彻底擦除；
 * 安全说明：
 *   - 本模块使用轻度异或流 + UTF-8 Base64 混淆存储于 localStorage，避免明文密码
 *     在开发者工具中直接裸露；后续正式发版可平滑替换为 Tauri 系统钥匙串插件
 *     （Windows Credential Manager / macOS Keychain），对外函数签名保持不变。
 * =============================================================================
 */

const REMEMBER_STORAGE_KEY = 'musicfree.auth.remembered.v1';
const OBFUSCATION_SEED = 'MF-Studio-Carbon-Brass-Local-Vault#2026';

export interface RememberedCredentials {
  account: string;
  password: string;
  savedAt: number;
}

/** 将 UTF-8 字符串按种子进行轻度可逆混淆并转为 Base64 */
function encodePayload(plainText: string): string {
  const textBytes = new TextEncoder().encode(plainText);
  const seedBytes = new TextEncoder().encode(OBFUSCATION_SEED);
  const out = new Uint8Array(textBytes.length);
  for (let i = 0; i < textBytes.length; i += 1) {
    out[i] = textBytes[i] ^ seedBytes[i % seedBytes.length] ^ ((i * 31) & 0xff);
  }
  let bin = '';
  for (let i = 0; i < out.length; i += 1) {
    bin += String.fromCharCode(out[i]);
  }
  return btoa(bin);
}

/** 将混淆后的 Base64 还原为 UTF-8 字符串 */
function decodePayload(encoded: string): string {
  const bin = atob(encoded);
  const bytes = new Uint8Array(bin.length);
  const seedBytes = new TextEncoder().encode(OBFUSCATION_SEED);
  for (let i = 0; i < bin.length; i += 1) {
    bytes[i] = bin.charCodeAt(i) ^ seedBytes[i % seedBytes.length] ^ ((i * 31) & 0xff);
  }
  return new TextDecoder().decode(bytes);
}

/** 读取本机已记住的账号与密码（损坏或不存在时安全返回 null） */
export function loadRememberedCredentials(): RememberedCredentials | null {
  try {
    const raw = localStorage.getItem(REMEMBER_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(decodePayload(raw)) as Partial<RememberedCredentials>;
    if (typeof parsed.account === 'string' && typeof parsed.password === 'string') {
      return {
        account: parsed.account,
        password: parsed.password,
        savedAt: typeof parsed.savedAt === 'number' ? parsed.savedAt : Date.now(),
      };
    }
    return null;
  } catch {
    localStorage.removeItem(REMEMBER_STORAGE_KEY);
    return null;
  }
}

/** 将账号与密码写入本机记住仓库 */
export function saveRememberedCredentials(account: string, password: string): void {
  const payload: RememberedCredentials = {
    account: account.trim(),
    password,
    savedAt: Date.now(),
  };
  localStorage.setItem(REMEMBER_STORAGE_KEY, encodePayload(JSON.stringify(payload)));
}

/** 彻底清除本机已记住的账号与密码 */
export function clearRememberedCredentials(): void {
  localStorage.removeItem(REMEMBER_STORAGE_KEY);
}
