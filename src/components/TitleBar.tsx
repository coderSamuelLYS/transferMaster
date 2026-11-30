import { ArrowLeft, Check, Copy, Moon, Settings, Sun } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { cn } from '../lib/utils';
import type { LocalDeviceInfo } from '../types';

export type WizardStep = 1 | 2 | 3 | 4 | 5;

interface TitleBarProps {
  step: WizardStep;
  canGoBack: boolean;
  onBack: () => void;
  theme: 'light' | 'dark';
  onToggleTheme: () => void;
  deviceInfo: LocalDeviceInfo | null;
  includeMockPeers: boolean;
  onToggleMockPeers: (val: boolean) => void;
  recoverySteps: string[];
  onDismissRecovery: () => void;
}

export function TitleBar({
  step,
  canGoBack,
  onBack,
  theme,
  onToggleTheme,
  deviceInfo,
  includeMockPeers,
  onToggleMockPeers,
  recoverySteps,
  onDismissRecovery,
}: TitleBarProps) {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const popoverRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!settingsOpen) return;
    const handleDown = (e: MouseEvent) => {
      if (popoverRef.current && !popoverRef.current.contains(e.target as Node)) {
        setSettingsOpen(false);
      }
    };
    window.addEventListener('mousedown', handleDown);
    return () => window.removeEventListener('mousedown', handleDown);
  }, [settingsOpen]);

  const handleCopyAddress = async () => {
    if (!deviceInfo) return;
    try {
      await navigator.clipboard.writeText(`${deviceInfo.ip}:${deviceInfo.controlPort}`);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  return (
    <header className="relative z-30 flex h-12 shrink-0 items-center justify-between border-b border-black/[0.06] dark:border-white/[0.06] bg-white/75 dark:bg-[#121215]/75 backdrop-blur-md px-4">
      {/* Left: Back arrow (steps 2-5) or Logo + transferMaster */}
      <div className="flex items-center gap-2 min-w-[140px]">
        {canGoBack && step > 1 ? (
          <button
            type="button"
            onClick={onBack}
            className="flex h-7 w-7 items-center justify-center rounded-md text-zinc-600 dark:text-zinc-400 hover:bg-zinc-200/70 dark:hover:bg-zinc-800 hover:text-zinc-900 dark:hover:text-zinc-100 active:scale-[0.96] transition-all"
            aria-label="返回上一步"
            title="返回上一步"
          >
            <ArrowLeft className="h-4 w-4" />
          </button>
        ) : (
          <svg
            width="20"
            height="20"
            viewBox="0 0 32 32"
            fill="none"
            aria-hidden="true"
            className="shrink-0"
          >
            <rect
              width="32"
              height="32"
              rx="8"
              className="fill-zinc-900 dark:fill-zinc-100"
            />
            <path
              d="M7 11.5H19L15.8 8.3H20L24.8 12.8L20 17.3H15.8L19 14.1H7V11.5Z"
              className="fill-white dark:fill-zinc-900"
            />
            <path
              d="M9 19.5H21L17.8 16.3H22L26.8 20.8L22 25.3H17.8L21 22.1H9V19.5Z"
              className="fill-zinc-400 dark:fill-zinc-500"
            />
          </svg>
        )}
        <span className="text-[13px] font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
          transferMaster
        </span>
      </div>

      {/* Center: 5-step subtle indicator on Steps 2-5 */}
      <div className="flex items-center justify-center">
        {step > 1 && (
          <div className="flex items-center gap-1.5" aria-label={`第 ${step} 步，共 5 步`}>
            {([1, 2, 3, 4, 5] as WizardStep[]).map((s) => (
              <span
                key={s}
                className={cn(
                  'h-1.5 rounded-full transition-all duration-200',
                  s === step
                    ? 'w-4 bg-zinc-900 dark:bg-zinc-100'
                    : s < step
                      ? 'w-1.5 bg-zinc-400 dark:bg-zinc-500'
                      : 'w-1.5 bg-zinc-300 dark:bg-zinc-700',
                )}
              />
            ))}
          </div>
        )}
      </div>

      {/* Right: Theme toggle + Settings popover */}
      <div ref={popoverRef} className="relative flex items-center justify-end gap-1 min-w-[140px]">
        <button
          type="button"
          onClick={onToggleTheme}
          className="flex h-7 w-7 items-center justify-center rounded-md text-zinc-500 dark:text-zinc-400 hover:bg-zinc-200/60 dark:hover:bg-zinc-800 hover:text-zinc-900 dark:hover:text-zinc-100 active:scale-[0.96] transition-all"
          title={theme === 'dark' ? '切换浅色模式' : '切换暗黑模式'}
          aria-label="切换主题"
        >
          {theme === 'dark' ? <Sun className="h-3.5 w-3.5" /> : <Moon className="h-3.5 w-3.5" />}
        </button>

        <button
          type="button"
          onClick={() => setSettingsOpen((v) => !v)}
          className={cn(
            'relative flex h-7 w-7 items-center justify-center rounded-md transition-all active:scale-[0.96]',
            settingsOpen
              ? 'bg-zinc-200/80 text-zinc-900 dark:bg-zinc-800 dark:text-zinc-100'
              : 'text-zinc-500 dark:text-zinc-400 hover:bg-zinc-200/60 dark:hover:bg-zinc-800 hover:text-zinc-900 dark:hover:text-zinc-100',
          )}
          title="连接与引擎详情"
          aria-label="设置与详情"
        >
          <Settings className="h-3.5 w-3.5" />
          {recoverySteps.length > 0 && (
            <span className="absolute top-1 right-1 h-1.5 w-1.5 rounded-full bg-amber-500" />
          )}
        </button>

        {settingsOpen && (
          <div className="absolute right-0 top-9 w-72 rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-3.5 shadow-lg">
            <div className="text-xs font-medium text-zinc-900 dark:text-zinc-100">
              本机与传输引擎
            </div>

            {deviceInfo && (
              <div className="mt-2.5 space-y-2 text-xs">
                <div className="flex items-center justify-between text-zinc-500 dark:text-zinc-400">
                  <span>设备名称</span>
                  <span className="font-medium text-zinc-800 dark:text-zinc-200 truncate max-w-[155px]">
                    {deviceInfo.hostname}
                  </span>
                </div>

                <div className="flex items-center justify-between text-zinc-500 dark:text-zinc-400">
                  <span>局域网端点</span>
                  <button
                    type="button"
                    onClick={handleCopyAddress}
                    className="inline-flex items-center gap-1 font-mono tabular-nums text-zinc-800 dark:text-zinc-200 hover:text-zinc-950 dark:hover:text-white"
                    title="点击复制"
                  >
                    <span>
                      {deviceInfo.ip}:{deviceInfo.controlPort}
                    </span>
                    {copied ? (
                      <Check className="h-3 w-3 text-emerald-500" />
                    ) : (
                      <Copy className="h-3 w-3 text-zinc-400" />
                    )}
                  </button>
                </div>

                <div className="flex items-center justify-between text-zinc-500 dark:text-zinc-400">
                  <span>底层通道</span>
                  <span className="font-mono text-[11px] text-zinc-700 dark:text-zinc-300">
                    {deviceInfo.isMockPlatform ? 'Mock 联调引擎' : 'SMB 3.x + Robocopy'}
                  </span>
                </div>

                {deviceInfo.isMockPlatform && (
                  <label className="mt-2 flex cursor-pointer items-center justify-between border-t border-black/[0.06] dark:border-white/[0.06] pt-2.5 text-zinc-600 dark:text-zinc-300">
                    <span>显示模拟旧电脑</span>
                    <input
                      type="checkbox"
                      checked={includeMockPeers}
                      onChange={(e) => onToggleMockPeers(e.target.checked)}
                      className="h-3.5 w-3.5 accent-zinc-900 dark:accent-zinc-100"
                    />
                  </label>
                )}
              </div>
            )}

            {recoverySteps.length > 0 && (
              <div className="mt-3 border-t border-black/[0.06] dark:border-white/[0.06] pt-2.5">
                <div className="flex items-center justify-between text-[11px] font-medium text-amber-600 dark:text-amber-400">
                  <span>已清理上次残留</span>
                  <button
                    type="button"
                    onClick={onDismissRecovery}
                    className="text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"
                  >
                    清除
                  </button>
                </div>
                <ul className="mt-1 space-y-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                  {recoverySteps.map((s, idx) => (
                    <li key={idx} className="truncate">
                      · {s}
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </div>
        )}
      </div>
    </header>
  );
}
