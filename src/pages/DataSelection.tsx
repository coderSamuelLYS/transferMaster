import {
  Check,
  Filter,
  Folder,
  FolderOpen,
  HardDrive,
  Loader2,
  Plus,
  Trash2,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { formatBytes, formatCount, middleTruncatePath } from '../lib/format';
import { api } from '../lib/tauri';
import { cn } from '../lib/utils';
import type {
  DiskSpaceInfo,
  LocalDeviceInfo,
  PeerInfo,
  PresetFolder,
  ReceiverManifestSummary,
  SelectedFolder,
} from '../types';

const DEFAULT_EXCLUDES = [
  'node_modules',
  '.git',
  'target',
  '__pycache__',
  '$RECYCLE.BIN',
  'System Volume Information',
  '.DS_Store',
];

interface DataSelectionProps {
  role: 'sender' | 'receiver';
  deviceInfo: LocalDeviceInfo | null;
  connectedPeer: PeerInfo | null;
  manifest: ReceiverManifestSummary | null;
  onManifestUpdated: (mf: ReceiverManifestSummary) => void;
  onStartTransfer: (info: {
    manifest?: ReceiverManifestSummary;
    targetRoot?: string;
    totalBytes: number;
    totalFiles: number;
  }) => void;
}

export function DataSelection({
  role,
  deviceInfo,
  connectedPeer,
  manifest,
  onManifestUpdated,
  onStartTransfer,
}: DataSelectionProps) {
  // Sender state
  const [presets, setPresets] = useState<PresetFolder[]>([]);
  const [customFolders, setCustomFolders] = useState<SelectedFolder[]>([]);
  const [scannedMap, setScannedMap] = useState<Record<string, SelectedFolder>>({});
  const [smartFilter, setSmartFilter] = useState(true);
  const [scanning, setScanning] = useState(false);

  // Receiver state
  const [targetRoot, setTargetRoot] = useState(manifest?.defaultTargetRoot ?? '');
  const [diskInfo, setDiskInfo] = useState<DiskSpaceInfo | null>(null);

  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Load presets on sender
  useEffect(() => {
    if (role !== 'sender') return;
    api
      .getSmartPresets()
      .then((list) => setPresets(list))
      .catch((e) => setError(String(e)));
  }, [role]);

  // Poll manifest when receiver is connected but sender has not started sharing yet
  useEffect(() => {
    if (role !== 'receiver' || !connectedPeer || manifest?.ready) return;
    const timer = setInterval(() => {
      api
        .receiverFetchManifest(
          connectedPeer.ip,
          connectedPeer.controlPort,
          connectedPeer.isMock,
        )
        .then((mf) => {
          onManifestUpdated(mf);
          if (!targetRoot && mf.defaultTargetRoot) {
            setTargetRoot(mf.defaultTargetRoot);
          }
        })
        .catch(() => {});
    }, 1800);
    return () => clearInterval(timer);
  }, [role, connectedPeer, manifest?.ready, onManifestUpdated, targetRoot]);

  useEffect(() => {
    if (role === 'receiver' && manifest?.defaultTargetRoot && !targetRoot) {
      setTargetRoot(manifest.defaultTargetRoot);
    }
  }, [role, manifest?.defaultTargetRoot, targetRoot]);

  const activeExcludes = useMemo(
    () => (smartFilter ? DEFAULT_EXCLUDES : []),
    [smartFilter],
  );

  const selectedSenderFolders = useMemo<SelectedFolder[]>(() => {
    const presetItems: SelectedFolder[] = presets
      .filter((p) => p.selected && p.exists)
      .map((p) => ({
        id: p.id,
        name: p.name.replace(/\s*\(.*?\)\s*/g, '').trim() || p.name,
        path: p.path,
        fileCount: scannedMap[p.id]?.fileCount ?? 0,
        totalBytes: scannedMap[p.id]?.totalBytes ?? 0,
      }));
    return [...presetItems, ...customFolders];
  }, [presets, customFolders, scannedMap]);

  const runScan = useCallback(
    async (folders: SelectedFolder[], excludes: string[]) => {
      if (folders.length === 0) return;
      setScanning(true);
      try {
        const scanned = await api.scanSelectedFolders(folders, excludes);
        setScannedMap((prev) => {
          const next = { ...prev };
          for (const item of scanned) {
            next[item.id] = item;
          }
          return next;
        });
      } catch {
        // ignore transient cancel
      } finally {
        setScanning(false);
      }
    },
    [],
  );

  const folderSignature = useMemo(
    () => selectedSenderFolders.map((f) => f.id).join(','),
    [selectedSenderFolders],
  );

  useEffect(() => {
    if (role !== 'sender' || selectedSenderFolders.length === 0) return;
    void runScan(selectedSenderFolders, activeExcludes);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [role, folderSignature, smartFilter]);

  const totalBytes = useMemo(() => {
    if (role === 'receiver') return manifest?.totalBytes ?? 0;
    return selectedSenderFolders.reduce(
      (sum, f) => sum + (scannedMap[f.id]?.totalBytes ?? f.totalBytes),
      0,
    );
  }, [role, manifest?.totalBytes, selectedSenderFolders, scannedMap]);

  const totalFiles = useMemo(() => {
    if (role === 'receiver') return manifest?.totalFiles ?? 0;
    return selectedSenderFolders.reduce(
      (sum, f) => sum + (scannedMap[f.id]?.fileCount ?? f.fileCount),
      0,
    );
  }, [role, manifest?.totalFiles, selectedSenderFolders, scannedMap]);

  // Check disk space (Receiver checks destination disk; Sender checks local disk for bar reference)
  useEffect(() => {
    const probePath =
      role === 'receiver'
        ? targetRoot
        : selectedSenderFolders[0]?.path ?? presets[0]?.path ?? '';
    if (!probePath) return;
    api
      .receiverCheckDiskSpace(probePath, totalBytes)
      .then(setDiskInfo)
      .catch(() => setDiskInfo(null));
  }, [role, targetRoot, totalBytes, selectedSenderFolders, presets]);

  const handleTogglePreset = (id: string) => {
    setPresets((prev) =>
      prev.map((p) => (p.id === id ? { ...p, selected: !p.selected } : p)),
    );
  };

  const handleAddCustom = async () => {
    const picked = await api.pickDirectory('添加自定义文件夹');
    if (!picked) return;
    const parts = picked.split(/[\\/]/).filter(Boolean);
    const name = parts[parts.length - 1] || picked;
    const item: SelectedFolder = {
      id: `custom-${Date.now()}`,
      name,
      path: picked,
      fileCount: 0,
      totalBytes: 0,
    };
    setCustomFolders((prev) =>
      prev.some((f) => f.path === picked) ? prev : [...prev, item],
    );
  };

  const handlePickTargetRoot = async () => {
    const picked = await api.pickDirectory('选择保存目录');
    if (picked) {
      setTargetRoot(picked);
    }
  };

  const handleStart = async () => {
    setError(null);
    setStarting(true);
    try {
      if (role === 'sender') {
        const scanned = await api.scanSelectedFolders(
          selectedSenderFolders,
          activeExcludes,
        );
        await api.senderStartSharing(scanned, activeExcludes);
        if (deviceInfo?.isMockPlatform) {
          await api.senderSimulatePairRequest();
        }
        const sumBytes = scanned.reduce((s, f) => s + f.totalBytes, 0);
        const sumFiles = scanned.reduce((s, f) => s + f.fileCount, 0);
        onStartTransfer({ totalBytes: sumBytes, totalFiles: sumFiles });
      } else {
        if (!manifest || !targetRoot.trim()) return;
        await api.receiverStartTransfer(targetRoot.trim());
        onStartTransfer({
          manifest,
          targetRoot: targetRoot.trim(),
          totalBytes: manifest.totalBytes,
          totalFiles: manifest.totalFiles,
        });
      }
    } catch (e) {
      setError(String(e));
      setStarting(false);
    }
  };

  // Receiver waiting for Sender to finish picking folders
  if (role === 'receiver' && (!manifest || !manifest.ready)) {
    return (
      <div className="flex h-full flex-col items-center justify-center px-8">
        <Loader2 className="h-6 w-6 animate-spin text-zinc-400" />
        <p className="mt-4 text-sm font-medium text-zinc-800 dark:text-zinc-200">
          等待旧电脑选择迁移目录
        </p>
        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
          旧电脑点击开始后将自动同步清单
        </p>
      </div>
    );
  }

  const insufficientSpace =
    role === 'receiver' && diskInfo !== null && !diskInfo.sufficient;
  const availableBytes = diskInfo?.availableBytes ?? 0;
  const spaceRatio =
    availableBytes > 0
      ? Math.min(100, Math.max(2, Math.round((totalBytes / availableBytes) * 100)))
      : 0;

  const canStart =
    !starting &&
    !insufficientSpace &&
    (role === 'sender'
      ? selectedSenderFolders.length > 0 && !scanning
      : Boolean(manifest?.ready && targetRoot.trim()));

  return (
    <div className="flex h-full flex-col">
      {/* Main Two-Column Content */}
      <div className="grid min-h-0 flex-1 grid-cols-12 gap-5 px-6 py-5">
        {/* Left: Migration Folders */}
        <div className="col-span-7 flex min-h-0 flex-col">
          <div className="mb-2.5 flex items-center justify-between px-0.5">
            <h2 className="text-xs font-medium text-zinc-500 dark:text-zinc-400">
              迁移目录
            </h2>
            <span className="font-mono tabular-nums text-xs text-zinc-400 dark:text-zinc-500">
              {scanning ? '统计中' : `${formatCount(totalFiles)} 个文件`}
            </span>
          </div>

          <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215]">
            <div className="flex-1 overflow-y-auto divide-y divide-black/[0.06] dark:divide-white/[0.06]">
              {role === 'sender' ? (
                <>
                  {presets.map((p) => {
                    const scanned = scannedMap[p.id];
                    const label = p.name.replace(/\s*\(.*?\)\s*/g, '').trim() || p.name;
                    return (
                      <label
                        key={p.id}
                        className={cn(
                          'flex cursor-pointer items-center justify-between gap-3 px-4 py-2.5 transition-colors',
                          p.exists
                            ? 'hover:bg-zinc-50 dark:hover:bg-white/[0.02]'
                            : 'cursor-not-allowed opacity-40',
                        )}
                      >
                        <div className="flex items-center gap-3 min-w-0">
                          <span
                            className={cn(
                              'flex h-4 w-4 shrink-0 items-center justify-center rounded border transition-colors',
                              p.selected && p.exists
                                ? 'border-zinc-900 bg-zinc-900 text-white dark:border-zinc-100 dark:bg-zinc-100 dark:text-zinc-900'
                                : 'border-zinc-300 dark:border-zinc-700',
                            )}
                          >
                            {p.selected && p.exists && <Check className="h-3 w-3 stroke-[2.5]" />}
                          </span>
                          <input
                            type="checkbox"
                            className="sr-only"
                            disabled={!p.exists}
                            checked={p.selected}
                            onChange={() => handleTogglePreset(p.id)}
                          />
                          <Folder className="h-4 w-4 shrink-0 text-zinc-400" />
                          <span className="truncate text-[13px] font-medium text-zinc-800 dark:text-zinc-200">
                            {label}
                          </span>
                        </div>

                        <span className="shrink-0 font-mono tabular-nums text-xs text-zinc-500 dark:text-zinc-400">
                          {scanned
                            ? formatBytes(scanned.totalBytes)
                            : p.exists
                              ? '—'
                              : '未找到'}
                        </span>
                      </label>
                    );
                  })}

                  {customFolders.map((c) => {
                    const scanned = scannedMap[c.id];
                    return (
                      <div
                        key={c.id}
                        className="flex items-center justify-between gap-3 px-4 py-2.5"
                      >
                        <div className="flex items-center gap-3 min-w-0">
                          <span className="flex h-4 w-4 shrink-0 items-center justify-center rounded border border-zinc-900 bg-zinc-900 text-white dark:border-zinc-100 dark:bg-zinc-100 dark:text-zinc-900">
                            <Check className="h-3 w-3 stroke-[2.5]" />
                          </span>
                          <Folder className="h-4 w-4 shrink-0 text-zinc-400" />
                          <span className="truncate text-[13px] font-medium text-zinc-800 dark:text-zinc-200">
                            {c.name}
                          </span>
                        </div>

                        <div className="flex items-center gap-2 shrink-0">
                          <span className="font-mono tabular-nums text-xs text-zinc-500 dark:text-zinc-400">
                            {scanned ? formatBytes(scanned.totalBytes) : '—'}
                          </span>
                          <button
                            type="button"
                            onClick={() =>
                              setCustomFolders((prev) => prev.filter((item) => item.id !== c.id))
                            }
                            className="rounded p-0.5 text-zinc-400 hover:text-zinc-700 dark:hover:text-zinc-200"
                            aria-label="移除目录"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </>
              ) : (
                manifest?.folders.map((f) => (
                  <div
                    key={f.shareName}
                    className="flex items-center justify-between gap-3 px-4 py-2.5"
                  >
                    <div className="flex items-center gap-3 min-w-0">
                      <Folder className="h-4 w-4 shrink-0 text-zinc-400" />
                      <span className="truncate text-[13px] font-medium text-zinc-800 dark:text-zinc-200">
                        {f.folderName}
                      </span>
                    </div>
                    <span className="shrink-0 font-mono tabular-nums text-xs text-zinc-500 dark:text-zinc-400">
                      {formatBytes(f.totalBytes)}
                    </span>
                  </div>
                ))
              )}
            </div>

            {role === 'sender' && (
              <button
                type="button"
                onClick={handleAddCustom}
                className="flex shrink-0 items-center justify-center gap-1.5 border-t border-black/[0.06] dark:border-white/[0.06] py-2.5 text-xs font-medium text-zinc-600 dark:text-zinc-400 hover:bg-zinc-50 dark:hover:bg-white/[0.02] hover:text-zinc-900 dark:hover:text-zinc-100 transition-colors"
              >
                <Plus className="h-3.5 w-3.5" />
                添加自定义文件夹
              </button>
            )}
          </div>
        </div>

        {/* Right: Smart Filter & Destination */}
        <div className="col-span-5 flex flex-col gap-3.5">
          <div>
            <div className="mb-2.5 px-0.5 text-xs font-medium text-zinc-500 dark:text-zinc-400">
              {role === 'sender' ? '智能过滤' : '迁移选项'}
            </div>

            <div className="rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-4">
              <div className="flex items-start justify-between gap-3">
                <div className="flex items-start gap-2.5">
                  <Filter className="mt-0.5 h-4 w-4 shrink-0 text-zinc-500 dark:text-zinc-400" />
                  <div>
                    <div className="text-[13px] font-medium text-zinc-900 dark:text-zinc-100">
                      跳过开发缓存
                    </div>
                    <div className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
                      自动忽略 node_modules、.git 等目录
                    </div>
                  </div>
                </div>

                {role === 'sender' && (
                  <button
                    type="button"
                    role="switch"
                    aria-checked={smartFilter}
                    onClick={() => setSmartFilter((v) => !v)}
                    className={cn(
                      'relative inline-flex h-5 w-9 shrink-0 cursor-pointer rounded-full transition-colors',
                      smartFilter ? 'bg-zinc-900 dark:bg-zinc-100' : 'bg-zinc-300 dark:bg-zinc-700',
                    )}
                  >
                    <span
                      className={cn(
                        'pointer-events-none inline-block h-4 w-4 translate-y-0.5 rounded-full bg-white dark:bg-zinc-900 transition-transform',
                        smartFilter ? 'translate-x-4.5' : 'translate-x-0.5',
                      )}
                    />
                  </button>
                )}
              </div>

              <div className="mt-3 rounded-lg bg-zinc-50 dark:bg-[#09090B] px-3 py-2 font-mono tabular-nums text-[11px] text-zinc-500 dark:text-zinc-400">
                {role === 'sender'
                  ? smartFilter
                    ? '预计可减少约 20% 零碎缓存文件'
                    : '将完整迁移所选目录内全部文件'
                  : manifest?.excludeDirs.length
                    ? `已跳过 ${manifest.excludeDirs.length} 类缓存目录`
                    : '未启用目录过滤'}
              </div>
            </div>
          </div>

          {role === 'receiver' && (
            <div className="rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-4">
              <div className="flex items-center justify-between">
                <span className="text-[13px] font-medium text-zinc-900 dark:text-zinc-100">
                  保存位置
                </span>
                <button
                  type="button"
                  onClick={handlePickTargetRoot}
                  className="inline-flex items-center gap-1 text-xs text-zinc-500 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  更改
                </button>
              </div>
              <div
                className="mt-2 truncate rounded-lg bg-zinc-50 dark:bg-[#09090B] px-3 py-2 font-mono text-xs text-zinc-700 dark:text-zinc-300"
                title={targetRoot}
              >
                {middleTruncatePath(targetRoot, 36)}
              </div>
            </div>
          )}

          {role === 'sender' && deviceInfo && !deviceInfo.isAdmin && !deviceInfo.isMockPlatform && (
            <div className="rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-4">
              <div className="text-[13px] font-medium text-zinc-900 dark:text-zinc-100">
                需要系统授权
              </div>
              <p className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
                创建临时访问通道需管理员权限
              </p>
              <button
                type="button"
                onClick={() => api.requestAdminElevation().catch((e) => setError(String(e)))}
                className="mt-3 w-full rounded-lg bg-zinc-900 dark:bg-zinc-100 py-1.5 text-xs font-medium text-white dark:text-zinc-900 active:scale-[0.98]"
              >
                以管理员身份继续
              </button>
            </div>
          )}

          {role === 'sender' && deviceInfo && deviceInfo.runningConflictingApps.length > 0 && (
            <p className="px-1 text-xs text-zinc-500 dark:text-zinc-400">
              建议先退出 {deviceInfo.runningConflictingApps.join('、')}，避免文件被占用
            </p>
          )}

          {error && (
            <p className="px-1 text-xs text-red-600 dark:text-red-400">{error}</p>
          )}
        </div>
      </div>

      {/* Bottom Fixed Action Bar */}
      <div className="flex shrink-0 items-center justify-between gap-6 border-t border-black/[0.06] dark:border-white/[0.06] bg-white/85 dark:bg-[#121215]/85 backdrop-blur-md px-6 py-3.5">
        <div className="flex-1 max-w-[480px]">
          <div className="flex items-center justify-between font-mono tabular-nums text-xs">
            <span className="flex items-center gap-1.5 text-zinc-700 dark:text-zinc-300">
              <HardDrive className="h-3.5 w-3.5 text-zinc-400" />
              待迁移 {formatBytes(totalBytes)}
            </span>
            <span
              className={cn(
                insufficientSpace
                  ? 'text-red-600 dark:text-red-400 font-medium'
                  : 'text-zinc-500 dark:text-zinc-400',
              )}
            >
              {availableBytes > 0
                ? insufficientSpace
                  ? `空间不足 · 可用 ${formatBytes(availableBytes)}`
                  : `目标盘可用 ${formatBytes(availableBytes)}`
                : `${formatCount(totalFiles)} 个文件`}
            </span>
          </div>

          <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-800">
            <div
              className={cn(
                'h-full rounded-full transition-all duration-300',
                insufficientSpace
                  ? 'bg-red-500'
                  : 'bg-zinc-900 dark:bg-zinc-100',
              )}
              style={{ width: `${availableBytes > 0 ? spaceRatio : totalBytes > 0 ? 25 : 0}%` }}
            />
          </div>
        </div>

        <button
          type="button"
          disabled={!canStart}
          onClick={handleStart}
          className="inline-flex h-9 shrink-0 items-center justify-center gap-2 rounded-lg bg-zinc-900 dark:bg-zinc-100 px-5 text-[13px] font-medium text-white dark:text-zinc-900 transition-all hover:opacity-90 active:scale-[0.98] disabled:cursor-not-allowed disabled:opacity-40"
        >
          {starting ? (
            <>
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              准备中
            </>
          ) : (
            '开始迁移'
          )}
        </button>
      </div>
    </div>
  );
}
