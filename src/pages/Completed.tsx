import { AnimatePresence, motion } from 'framer-motion';
import {
  AlertCircle,
  Check,
  ChevronDown,
  ChevronUp,
  RotateCcw,
  ShieldCheck,
} from 'lucide-react';
import { useState } from 'react';
import { formatBytes, formatDurationZh, formatSpeed } from '../lib/format';
import { api } from '../lib/tauri';
import type { FailedFileItem, TransferProgressEvent } from '../types';

interface CompletedProps {
  role: 'sender' | 'receiver';
  progress: TransferProgressEvent | null;
  failedFiles: FailedFileItem[];
  onRetrySuccess: (remaining: FailedFileItem[]) => void;
  onFinish: () => void;
}

export function Completed({
  role,
  progress,
  failedFiles,
  onRetrySuccess,
  onFinish,
}: CompletedProps) {
  const [retrying, setRetrying] = useState(false);
  const [failedOpen, setFailedOpen] = useState(false);

  const cancelled = progress?.status === 'cancelled';
  const totalBytes = progress?.transferredBytes || progress?.totalBytes || 0;
  const elapsed = progress?.elapsedSeconds ?? 0;
  const avgSpeed = progress?.avgSpeedBps ?? 0;

  const handleRetry = async () => {
    if (failedFiles.length === 0 || retrying) return;
    setRetrying(true);
    try {
      const remaining = await api.receiverRetryFailed(failedFiles);
      onRetrySuccess(remaining);
    } finally {
      setRetrying(false);
    }
  };

  return (
    <div className="flex h-full flex-col items-center justify-center px-8">
      <div className="w-full max-w-[500px] text-center">
        <div className="mx-auto flex h-12 w-12 items-center justify-center rounded-full bg-emerald-500/12 text-emerald-600 dark:text-emerald-400">
          <Check className="h-6 w-6 stroke-[2.2]" />
        </div>

        <h1 className="mt-4 text-xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
          {cancelled ? '迁移已取消' : '迁移已完成'}
        </h1>

        {/* 3-Column Summary Card */}
        <div className="mt-5 grid grid-cols-3 divide-x divide-black/[0.06] dark:divide-white/[0.06] rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] py-3.5">
          <div>
            <div className="text-[11px] text-zinc-500 dark:text-zinc-400">总大小</div>
            <div className="mt-1 font-mono tabular-nums text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              {formatBytes(totalBytes)}
            </div>
          </div>
          <div>
            <div className="text-[11px] text-zinc-500 dark:text-zinc-400">总耗时</div>
            <div className="mt-1 font-mono tabular-nums text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              {formatDurationZh(elapsed)}
            </div>
          </div>
          <div>
            <div className="text-[11px] text-zinc-500 dark:text-zinc-400">平均速度</div>
            <div className="mt-1 font-mono tabular-nums text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              {formatSpeed(avgSpeed)}
            </div>
          </div>
        </div>

        {/* Security Endorsement Bar */}
        <div className="mt-3.5 flex items-center justify-center gap-2 rounded-xl border border-emerald-500/20 bg-emerald-500/[0.06] px-4 py-2.5 text-xs text-emerald-700 dark:text-emerald-300">
          <ShieldCheck className="h-4 w-4 shrink-0" />
          <span>已自动销毁旧电脑临时共享与账号，系统无残留</span>
        </div>

        {/* Failed Files Fallback Card */}
        {role === 'receiver' && failedFiles.length > 0 && (
          <div className="mt-3.5 rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] text-left">
            <div className="flex items-center justify-between px-4 py-2.5">
              <button
                type="button"
                onClick={() => setFailedOpen((v) => !v)}
                className="flex items-center gap-2 text-xs font-medium text-zinc-800 dark:text-zinc-200"
              >
                <AlertCircle className="h-3.5 w-3.5 text-amber-500" />
                <span>有 {failedFiles.length} 个文件未能传输</span>
                {failedOpen ? (
                  <ChevronUp className="h-3.5 w-3.5 text-zinc-400" />
                ) : (
                  <ChevronDown className="h-3.5 w-3.5 text-zinc-400" />
                )}
              </button>

              <button
                type="button"
                disabled={retrying}
                onClick={handleRetry}
                className="inline-flex items-center gap-1 rounded-lg bg-zinc-900 dark:bg-zinc-100 px-3 py-1 text-xs font-medium text-white dark:text-zinc-900 active:scale-[0.98] disabled:opacity-50"
              >
                <RotateCcw className={`h-3 w-3 ${retrying ? 'animate-spin' : ''}`} />
                {retrying ? '重试中' : '重试失败项'}
              </button>
            </div>

            <AnimatePresence initial={false}>
              {failedOpen && (
                <motion.div
                  initial={{ height: 0, opacity: 0 }}
                  animate={{ height: 'auto', opacity: 1 }}
                  exit={{ height: 0, opacity: 0 }}
                  transition={{ duration: 0.16 }}
                  className="overflow-hidden border-t border-black/[0.06] dark:border-white/[0.06]"
                >
                  <div className="max-h-24 overflow-y-auto divide-y divide-black/[0.05] dark:divide-white/[0.05] px-4 py-1.5 text-xs">
                    {failedFiles.map((f, idx) => (
                      <div key={idx} className="py-1.5">
                        <div className="truncate font-mono text-zinc-800 dark:text-zinc-200">
                          {f.relativePath}
                        </div>
                        <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                          {f.reason}
                        </div>
                      </div>
                    ))}
                  </div>
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        )}

        <button
          type="button"
          onClick={onFinish}
          className="mt-6 h-9 rounded-lg bg-zinc-900 dark:bg-zinc-100 px-8 text-[13px] font-medium text-white dark:text-zinc-900 hover:opacity-90 active:scale-[0.98] transition-all"
        >
          完成
        </button>
      </div>
    </div>
  );
}
