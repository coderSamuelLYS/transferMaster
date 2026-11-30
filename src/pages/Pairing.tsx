import { AnimatePresence, motion } from 'framer-motion';
import { ChevronRight, Laptop, Loader2, RefreshCw, Shield } from 'lucide-react';
import { useState } from 'react';
import { OtpInput } from '../components/OtpInput';
import { isValidIpv4 } from '../lib/format';
import { api } from '../lib/tauri';
import { cn } from '../lib/utils';
import type {
  LocalDeviceInfo,
  PairRequestedEvent,
  PeerInfo,
  ReceiverManifestSummary,
} from '../types';

interface PairingProps {
  role: 'sender' | 'receiver';
  deviceInfo: LocalDeviceInfo | null;
  senderPin: string | null;
  pairRequested: PairRequestedEvent | null;
  peers: PeerInfo[];
  onRefreshPeers: () => void;
  onProbeManualPeer: (ip: string, port: number) => Promise<void>;
  onSenderMockPaired: () => void;
  onReceiverPaired: (peer: PeerInfo, manifest: ReceiverManifestSummary) => void;
}

export function Pairing({
  role,
  deviceInfo,
  senderPin,
  pairRequested,
  peers,
  onRefreshPeers,
  onProbeManualPeer,
  onSenderMockPaired,
  onReceiverPaired,
}: PairingProps) {
  const [selectedPeer, setSelectedPeer] = useState<PeerInfo | null>(null);
  const [challenge, setChallenge] = useState<{ pairId: string; saltHex: string } | null>(null);
  const [verifying, setVerifying] = useState(false);
  const [pinError, setPinError] = useState<string | null>(null);
  const [connectError, setConnectError] = useState<string | null>(null);

  const [showManual, setShowManual] = useState(false);
  const [manualIp, setManualIp] = useState('');
  const [manualPort, setManualPort] = useState('48556');
  const [probing, setProbing] = useState(false);
  const [elevating, setElevating] = useState(false);

  if (role === 'sender') {
    if (deviceInfo && !deviceInfo.isMockPlatform && !deviceInfo.isAdmin) {
      return (
        <div className="flex h-full flex-col items-center justify-center px-8">
          <div className="flex w-full max-w-[400px] flex-col items-center rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-7 text-center">
            <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-zinc-100 dark:bg-zinc-800/80 text-zinc-900 dark:text-zinc-100">
              <Shield className="h-5 w-5" />
            </div>
            <h2 className="mt-4 text-base font-semibold text-zinc-900 dark:text-zinc-100">
              需要管理员权限
            </h2>
            <p className="mt-1.5 text-xs text-zinc-500 dark:text-zinc-400">
              用于临时放行防火墙并创建一次性共享
            </p>
            {connectError && (
              <p className="mt-3 text-xs text-red-600 dark:text-red-400">{connectError}</p>
            )}
            <button
              type="button"
              disabled={elevating}
              onClick={() => {
                setElevating(true);
                setConnectError(null);
                api.requestAdminElevation().catch((e) => {
                  setConnectError(String(e));
                  setElevating(false);
                });
              }}
              className="mt-5 inline-flex h-9 w-full items-center justify-center rounded-lg bg-zinc-900 dark:bg-zinc-100 text-[13px] font-medium text-white dark:text-zinc-900 hover:opacity-90 active:scale-[0.98] disabled:opacity-50"
            >
              {elevating ? '正在重启授权...' : '授权并继续'}
            </button>
          </div>
        </div>
      );
    }

    const rawPin = pairRequested?.pin ?? senderPin;
    const formattedPin =
      rawPin && rawPin.length >= 6 ? `${rawPin.slice(0, 3)} ${rawPin.slice(3, 6)}` : '--- ---';

    return (
      <div className="flex h-full flex-col items-center justify-center px-8">
        <div className="flex items-center gap-2 text-xs text-zinc-500 dark:text-zinc-400">
          <span className="relative flex h-2 w-2">
            <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-emerald-400 opacity-60" />
            <span className="relative inline-flex h-2 w-2 rounded-full bg-emerald-500" />
          </span>
          <span>
            {pairRequested ? `正在与 ${pairRequested.peerHostname} 配对` : '等待新电脑连接'}
          </span>
        </div>

        <div className="mt-6 rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] px-10 py-7">
          <div className="font-mono tabular-nums text-[44px] font-semibold leading-none tracking-[0.12em] text-zinc-900 dark:text-zinc-100">
            {formattedPin}
          </div>
        </div>

        <p className="mt-5 text-sm text-zinc-600 dark:text-zinc-400">
          请在新电脑上选择本机并输入此代码
        </p>

        <div className="mt-8 flex flex-col items-center gap-3">
          <span className="text-xs text-zinc-400 dark:text-zinc-500">
            本机名称 · {deviceInfo?.hostname ?? 'transferMaster'}
          </span>

          {deviceInfo?.isMockPlatform && (
            <button
              type="button"
              onClick={onSenderMockPaired}
              className="rounded-lg px-3 py-1.5 text-xs text-zinc-400 hover:bg-zinc-200/60 hover:text-zinc-700 dark:text-zinc-500 dark:hover:bg-zinc-800 dark:hover:text-zinc-300 active:scale-[0.98] transition-all"
            >
              模拟新电脑完成配对
            </button>
          )}
        </div>
      </div>
    );
  }

  const handleSelectPeer = async (peer: PeerInfo) => {
    setConnectError(null);
    setPinError(null);
    try {
      const res = await api.receiverRequestPair(peer.ip, peer.controlPort, peer.isMock);
      setSelectedPeer(peer);
      setChallenge({ pairId: res.pairId, saltHex: res.saltHex });
    } catch (e) {
      setConnectError(String(e));
    }
  };

  const handleOtpComplete = async (pin: string) => {
    if (!selectedPeer || !challenge || verifying) return;
    setVerifying(true);
    setPinError(null);
    try {
      await api.receiverVerifyPair(
        selectedPeer.ip,
        selectedPeer.controlPort,
        challenge.pairId,
        challenge.saltHex,
        pin,
        selectedPeer.isMock,
      );
      const manifest = await api.receiverFetchManifest(
        selectedPeer.ip,
        selectedPeer.controlPort,
        selectedPeer.isMock,
      );
      onReceiverPaired(selectedPeer, manifest);
    } catch (e) {
      setPinError(String(e));
    } finally {
      setVerifying(false);
    }
  };

  const handleManualProbe = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!isValidIpv4(manualIp)) {
      setConnectError('请输入有效的 IPv4 地址');
      return;
    }
    const port = Number(manualPort);
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      setConnectError('端口范围应为 1 ~ 65535');
      return;
    }
    setProbing(true);
    setConnectError(null);
    try {
      await onProbeManualPeer(manualIp.trim(), port);
      setShowManual(false);
      setManualIp('');
    } catch (err) {
      setConnectError(String(err));
    } finally {
      setProbing(false);
    }
  };

  return (
    <div className="flex h-full flex-col items-center justify-center px-8">
      <AnimatePresence mode="wait">
        {selectedPeer && challenge ? (
          <motion.div
            key="otp-view"
            initial={{ opacity: 0, x: 16 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: -16 }}
            transition={{ duration: 0.18 }}
            className="flex w-full max-w-[440px] flex-col items-center rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-7"
          >
            <h2 className="text-base font-semibold text-zinc-900 dark:text-zinc-100">
              输入配对代码
            </h2>
            <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
              查看 {selectedPeer.hostname} 屏幕上的 6 位数字
            </p>

            <div className="mt-6">
              <OtpInput
                disabled={verifying}
                hasError={Boolean(pinError)}
                onChange={() => pinError && setPinError(null)}
                onComplete={handleOtpComplete}
              />
            </div>

            {selectedPeer.isMock && (
              <p className="mt-3 font-mono text-[11px] text-zinc-400 dark:text-zinc-500">
                模拟配对码 123456
              </p>
            )}

            <div className="mt-4 h-5 flex items-center justify-center">
              {verifying ? (
                <span className="inline-flex items-center gap-1.5 text-xs text-zinc-500 dark:text-zinc-400">
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  正在验证
                </span>
              ) : pinError ? (
                <span className="text-xs text-red-600 dark:text-red-400">{pinError}</span>
              ) : null}
            </div>

            <button
              type="button"
              onClick={() => {
                setSelectedPeer(null);
                setChallenge(null);
                setPinError(null);
              }}
              className="mt-3 text-xs text-zinc-500 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100 transition-colors"
            >
              选择其他设备
            </button>
          </motion.div>
        ) : (
          <motion.div
            key="peer-list"
            initial={{ opacity: 0, x: -16 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: 16 }}
            transition={{ duration: 0.18 }}
            className="w-full max-w-[460px]"
          >
            <div className="mb-3 flex items-center justify-between px-1">
              <h2 className="text-base font-semibold text-zinc-900 dark:text-zinc-100">
                选择要连接的旧电脑
              </h2>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => {
                    setShowManual((v) => !v);
                    setConnectError(null);
                  }}
                  className="text-xs text-zinc-500 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100 transition-colors"
                >
                  手动输入 IP
                </button>
                <button
                  type="button"
                  onClick={onRefreshPeers}
                  className="flex h-6 w-6 items-center justify-center rounded-md text-zinc-500 hover:bg-zinc-200/60 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
                  aria-label="刷新设备列表"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>

            {showManual && (
              <form
                onSubmit={handleManualProbe}
                className="mb-3 flex items-center gap-2 rounded-xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215] p-2.5"
              >
                <input
                  type="text"
                  value={manualIp}
                  onChange={(e) => setManualIp(e.target.value)}
                  placeholder="旧电脑 IP 地址"
                  className="flex-1 bg-transparent px-2 py-1 font-mono text-xs text-zinc-900 dark:text-zinc-100 placeholder:text-zinc-400 outline-none"
                />
                <input
                  type="text"
                  value={manualPort}
                  onChange={(e) => setManualPort(e.target.value)}
                  className="w-16 rounded-md border border-black/[0.08] dark:border-white/[0.08] bg-zinc-50 dark:bg-[#09090B] px-2 py-1 text-center font-mono text-xs text-zinc-900 dark:text-zinc-100 outline-none"
                />
                <button
                  type="submit"
                  disabled={probing}
                  className="rounded-lg bg-zinc-900 dark:bg-zinc-100 px-3 py-1.5 text-xs font-medium text-white dark:text-zinc-900 active:scale-[0.98] disabled:opacity-50"
                >
                  {probing ? '连接中' : '连接'}
                </button>
              </form>
            )}

            <div className="overflow-hidden rounded-2xl border border-black/[0.08] dark:border-white/[0.08] bg-white dark:bg-[#121215]">
              {peers.length === 0 ? (
                <div className="flex flex-col items-center justify-center py-12 text-center">
                  <Loader2 className="h-5 w-5 animate-spin text-zinc-400" />
                  <p className="mt-3 text-xs text-zinc-500 dark:text-zinc-400">
                    正在搜索局域网内的设备
                  </p>
                </div>
              ) : (
                <div className="max-h-[280px] overflow-y-auto divide-y divide-black/[0.06] dark:divide-white/[0.06]">
                  {peers.map((peer) => (
                    <button
                      key={peer.deviceId}
                      type="button"
                      onClick={() => handleSelectPeer(peer)}
                      className="group flex w-full items-center justify-between px-4 py-3.5 text-left transition-colors hover:bg-zinc-50 dark:hover:bg-white/[0.03] active:scale-[0.99]"
                    >
                      <div className="flex items-center gap-3 min-w-0">
                        <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-zinc-100 dark:bg-zinc-800/80 text-zinc-700 dark:text-zinc-300">
                          <Laptop className="h-4 w-4" />
                        </div>
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <span className="truncate text-sm font-medium text-zinc-900 dark:text-zinc-100">
                              {peer.hostname}
                            </span>
                            <span
                              className={cn(
                                'h-1.5 w-1.5 shrink-0 rounded-full',
                                peer.role === 'sender' ? 'bg-emerald-500' : 'bg-zinc-400',
                              )}
                            />
                          </div>
                          <div className="text-xs text-zinc-400 dark:text-zinc-500">
                            {peer.role === 'sender' ? '等待配对' : '在线设备'}
                          </div>
                        </div>
                      </div>
                      <ChevronRight className="h-4 w-4 shrink-0 text-zinc-400 transition-transform group-hover:translate-x-0.5" />
                    </button>
                  ))}
                </div>
              )}
            </div>

            {connectError && (
              <p className="mt-2.5 text-center text-xs text-red-600 dark:text-red-400">
                {connectError}
              </p>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
