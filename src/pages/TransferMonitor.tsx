import { AnimatePresence, motion } from 'framer-motion';
import { ChevronDown, ChevronUp, Pause, Play } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { SpeedSparkline } from '../components/SpeedSparkline';
import { formatBytes, formatEtaZh, splitSpeedValue } from '../lib/format';
import { api } from '../lib/tauri';
import type { LogLineEvent, SpeedSample, TransferProgressEvent } from '../types';

interface TransferMonitorProps {
  role: 'sender' | 'receiver';
  progress: TransferProgressEvent | null;
  totalBytesHint: number;
  logs: LogLineEvent[];
  speedSamples: SpeedSample[];
  onSenderStopped: (steps: string[]) => void;
}

export function TransferMonitor({
  role,
  progress,
  totalBytesHint,
  logs,
  speedSamples,
  onSenderStopped,
}: TransferMonitorProps) {
  const [logsOpen, setLogsOpen] = useState(false);
  const [confirmCancel, setConfirmCancel] = useState(false);
  const logEndRef = useRef<HTMLDivElement | null>(null);

  const status = progress?.status ?? 'running';
  const totalBytes = progress?.totalBytes || totalBytesHint;
  const transferredBytes = progress?.transferredBytes ?? 0;
  const speedBps = progress?.speedBps ?? 0;
  const etaSeconds = progress?.etaSeconds;
  const pct =
    totalBytes > 0
      ? Math.min(100, Math.round((transferredBytes / totalBytes) * 100))
      : 0;

  const { value: speedVal, unit: speedUnit } = splitSpeedValue(speedBps);

  useEffect(() => {
    if (logsOpen) {
      logEndRef.current?.scrollIntoView({ behavior: 'smooth' });
    }
  }, [logs.length, logsOpen]);

  const handlePauseResume = async () => {
    if (status === 'paused') {
      await api.receiverResumeTransfer();
    } else {
      await api.receiverPauseTransfer();
    }
  };

  const handleCancel = async () => {
    if (role === 'sender') {
      const steps = await api.senderStopAndCleanup();
      onSenderStopped(steps);
      return;
    }
    if (!confirmCancel) {
      setConfirmCancel(true);
      return;
    }
    setConfirmCancel(false);
    await api.receiverCancelTransfer();
  };

  return (
    <div className="flex h-full flex-col justify-between px-8 py-6">
      {/* Core Telemetry Area */}
      <div className="flex flex-1 flex-col justify-center">
        <div className="flex items-baseline justify-between gap-4">
          <div className="flex items-baseline gap-2">
            <span className="font-mono tabular-nums text-[44px] font-semibold leading-none tracking-tight text-zinc-900 dark:text-zinc-100">
              {status === 'paused' ? '已暂停' : speedVal}
            </span>
            {status !== 'paused' && (
              <span className="font-mono text-base font-medium text-zinc-400 dark:text-zinc-500">
                {speedUnit}
              </span>
            )}
          </div>

          <div className="text-right font-mono tabular-nums">
            <div className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
              {pct}% · {status === 'paused' ? '等待继续' : formatEtaZh(etaSeconds)}
            </div>
            <div className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
              {formatBytes(transferredBytes)} / {formatBytes(totalBytes)}
            </div>
          </div>
        </div>

        {/* Micro Sparkline + Total Progress Bar */}
        <div className="mt-6 rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-4">
          <SpeedSparkline samples={speedSamples} />
          <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-800">
            <div
              className="h-full rounded-full bg-zinc-900 dark:bg-zinc-100 transition-all duration-300"
              style={{ width: `${pct}%` }}
            />
          </div>
        </div>

        {/* Current File Single Line */}
        <div className="mt-3 px-0.5">
          <p className="truncate font-mono text-xs text-zinc-500 dark:text-zinc-400">
            {progress?.currentFile || '正在建立传输通道...'}
          </p>
        </div>

        {/* Collapsible Real-time Logs */}
        <AnimatePresence initial={false}>
          {logsOpen && (
            <motion.div
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: 120, opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              transition={{ duration: 0.18 }}
              className="mt-3 overflow-hidden rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-zinc-950"
            >
              <div className="h-[120px] overflow-y-auto p-3 font-mono text-[11px] leading-relaxed text-zinc-300">
                {logs.length === 0 ? (
                  <div className="text-zinc-500">暂无日志输出</div>
                ) : (
                  logs.map((line, i) => (
                    <div
                      key={i}
                      className={
                        line.level === 'error'
                          ? 'text-red-400'
                          : line.level === 'warn'
                            ? 'text-amber-300'
                            : 'text-zinc-300'
                      }
                    >
                      <span className="mr-2 text-zinc-600">{line.timestamp}</span>
                      {line.message}
                    </div>
                  ))
                )}
                <div ref={logEndRef} />
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      {/* Bottom Controls */}
      <div className="flex shrink-0 items-center justify-between pt-4">
        {role === 'receiver' ? (
          <button
            type="button"
            onClick={() => setLogsOpen((v) => !v)}
            className="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs text-zinc-500 hover:bg-zinc-200/60 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100 transition-colors"
          >
            <span>查看实时日志</span>
            {logsOpen ? (
              <ChevronDown className="h-3.5 w-3.5" />
            ) : (
              <ChevronUp className="h-3.5 w-3.5" />
            )}
          </button>
        ) : (
          <span className="text-xs text-zinc-400 dark:text-zinc-500">
            正在向新电脑发送数据
          </span>
        )}

        <div className="flex items-center gap-2.5">
          {role === 'receiver' && (
            <button
              type="button"
              onClick={handlePauseResume}
              className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] px-3.5 text-xs font-medium text-zinc-800 dark:text-zinc-200 hover:bg-zinc-50 dark:hover:bg-zinc-800/70 active:scale-[0.98] transition-all"
            >
              {status === 'paused' ? (
                <>
                  <Play className="h-3.5 w-3.5" />
                  继续
                </>
              ) : (
                <>
                  <Pause className="h-3.5 w-3.5" />
                  暂停
                </>
              )}
            </button>
          )}

          {confirmCancel ? (
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={handleCancel}
                className="h-8 rounded-lg bg-red-600 px-3.5 text-xs font-medium text-white active:scale-[0.98]"
              >
                确认取消
              </button>
              <button
                type="button"
                onClick={() => setConfirmCancel(false)}
                className="h-8 rounded-lg px-2.5 text-xs text-zinc-500 hover:text-zinc-800 dark:hover:text-zinc-200"
              >
                继续
              </button>
            </div>
          ) : (
            <button
              type="button"
              onClick={handleCancel}
              className="h-8 rounded-lg border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] px-3.5 text-xs font-medium text-zinc-600 dark:text-zinc-400 hover:text-red-600 dark:hover:text-red-400 active:scale-[0.98] transition-all"
            >
              取消
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
