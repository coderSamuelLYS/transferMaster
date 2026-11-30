import { AnimatePresence, motion } from 'framer-motion';
import { useCallback, useEffect, useRef, useState } from 'react';
import { TitleBar, type WizardStep } from './components/TitleBar';
import { api, events } from './lib/tauri';
import { Completed } from './pages/Completed';
import { DataSelection } from './pages/DataSelection';
import { Pairing } from './pages/Pairing';
import { RoleSelect } from './pages/RoleSelect';
import { TransferMonitor } from './pages/TransferMonitor';
import type {
  FailedFileItem,
  LocalDeviceInfo,
  LogLineEvent,
  PairRequestedEvent,
  PeerInfo,
  ReceiverManifestSummary,
  SpeedSample,
  TransferProgressEvent,
} from './types';

const slideVariants = {
  enter: (dir: number) => ({
    x: dir > 0 ? 24 : -24,
    opacity: 0,
  }),
  center: {
    x: 0,
    opacity: 1,
  },
  exit: (dir: number) => ({
    x: dir > 0 ? -24 : 24,
    opacity: 0,
  }),
};

export function App() {
  const [theme, setTheme] = useState<'light' | 'dark'>(() =>
    document.documentElement.classList.contains('dark') ? 'dark' : 'light',
  );
  const [step, setStep] = useState<WizardStep>(1);
  const [direction, setDirection] = useState<number>(1);
  const [role, setRole] = useState<'sender' | 'receiver' | null>(null);

  const [deviceInfo, setDeviceInfo] = useState<LocalDeviceInfo | null>(null);
  const [recoverySteps, setRecoverySteps] = useState<string[]>([]);
  const [peers, setPeers] = useState<PeerInfo[]>([]);
  const [includeMockPeers, setIncludeMockPeers] = useState(true);

  const [pairRequested, setPairRequested] = useState<PairRequestedEvent | null>(null);
  const [senderPin, setSenderPin] = useState<string | null>(null);
  const [connectedPeer, setConnectedPeer] = useState<PeerInfo | null>(null);
  const [manifest, setManifest] = useState<ReceiverManifestSummary | null>(null);

  const [totalBytesHint, setTotalBytesHint] = useState(0);
  const [progress, setProgress] = useState<TransferProgressEvent | null>(null);
  const [failedFiles, setFailedFiles] = useState<FailedFileItem[]>([]);
  const [logs, setLogs] = useState<LogLineEvent[]>([]);
  const [speedSamples, setSpeedSamples] = useState<SpeedSample[]>([]);

  const stepRef = useRef(step);
  const roleRef = useRef(role);
  const receiverCleanedRef = useRef(false);

  useEffect(() => {
    stepRef.current = step;
    roleRef.current = role;
  }, [step, role]);

  const toggleTheme = () => {
    setTheme((prev) => {
      const next = prev === 'dark' ? 'light' : 'dark';
      document.documentElement.classList.toggle('dark', next === 'dark');
      localStorage.setItem('transfermaster-theme', next);
      return next;
    });
  };

  const refreshPeers = useCallback(async () => {
    try {
      const list = await api.getDiscoveredPeers(includeMockPeers);
      setPeers(list);
    } catch {
      // ignore transient errors
    }
  }, [includeMockPeers]);

  useEffect(() => {
    api
      .getLocalDeviceInfo()
      .then((info) => {
        setDeviceInfo(info);
        if (info.initialRole === 'sender') {
          setRole('sender');
          setStep(2);
          api
            .senderGetStatus()
            .then((st) => {
              if (st.pendingPin) setSenderPin(st.pendingPin);
            })
            .catch(() => {});
        }
      })
      .catch(() => {});
    api.getRecoveryNotice().then(setRecoverySteps).catch(() => {});
  }, []);

  useEffect(() => {
    void refreshPeers();
    const timer = setInterval(() => {
      void refreshPeers();
    }, 2000);
    return () => clearInterval(timer);
  }, [refreshPeers]);

  useEffect(() => {
    const unlisteners: Array<() => void> = [];

    events
      .onSenderPairRequested((ev) => {
        setPairRequested(ev);
        setSenderPin(ev.pin);
      })
      .then((u) => unlisteners.push(u));

    events
      .onSenderPinUpdated((pin) => {
        setSenderPin(pin);
      })
      .then((u) => unlisteners.push(u));

    events
      .onSenderPaired(() => {
        if (roleRef.current === 'sender' && stepRef.current === 2) {
          setDirection(1);
          setStep(3);
        }
      })
      .then((u) => unlisteners.push(u));

    events
      .onSenderReceiverProgress((ev) => {
        setProgress(ev);
        setSpeedSamples((prev) => [...prev.slice(-59), { t: Date.now(), bps: ev.speedBps }]);
      })
      .then((u) => unlisteners.push(u));

    events
      .onSenderFinished(() => {
        if (roleRef.current === 'sender') {
          setDirection(1);
          setStep(5);
        }
      })
      .then((u) => unlisteners.push(u));

    events
      .onTransferProgress((ev) => {
        setProgress(ev);
        setSpeedSamples((prev) => [...prev.slice(-59), { t: Date.now(), bps: ev.speedBps }]);

        if (
          ev.status === 'completed' ||
          ev.status === 'cancelled' ||
          ev.status === 'failed'
        ) {
          setFailedFiles(ev.failedFiles ?? []);
          if ((ev.failedFiles?.length ?? 0) === 0 && !receiverCleanedRef.current) {
            receiverCleanedRef.current = true;
            api.receiverFinishAndCleanup(ev.status === 'cancelled').catch(() => {});
          }
          setDirection(1);
          setStep(5);
        }
      })
      .then((u) => unlisteners.push(u));

    events
      .onTransferLog((ev) => {
        setLogs((prev) => [...prev.slice(-249), ev]);
      })
      .then((u) => unlisteners.push(u));

    return () => {
      for (const u of unlisteners) {
        u();
      }
    };
  }, []);

  const resetToHome = useCallback(async () => {
    if (roleRef.current === 'receiver' && !receiverCleanedRef.current && stepRef.current >= 4) {
      receiverCleanedRef.current = true;
      await api.receiverFinishAndCleanup(false).catch(() => {});
    }
    await api.setRole('idle').catch(() => {});
    setDirection(-1);
    setRole(null);
    setPairRequested(null);
    setSenderPin(null);
    setConnectedPeer(null);
    setManifest(null);
    setProgress(null);
    setFailedFiles([]);
    setLogs([]);
    setSpeedSamples([]);
    setTotalBytesHint(0);
    receiverCleanedRef.current = false;
    setStep(1);
  }, []);

  const handleSelectRole = async (chosen: 'sender' | 'receiver') => {
    await api.setRole(chosen).catch(() => {});
    setRole(chosen);
    setPairRequested(null);
    setSenderPin(null);
    setConnectedPeer(null);
    setManifest(null);
    setProgress(null);
    setFailedFiles([]);
    setLogs([]);
    setSpeedSamples([]);
    receiverCleanedRef.current = false;
    setDirection(1);
    setStep(2);
    if (chosen === 'sender') {
      api
        .senderGetStatus()
        .then((st) => {
          if (st.pendingPin) setSenderPin(st.pendingPin);
        })
        .catch(() => {});
    }
  };

  const handleBack = () => {
    if (step === 2) {
      void resetToHome();
    } else if (step === 3) {
      setDirection(-1);
      setStep(2);
    }
  };

  const handleProbeManualPeer = async (ip: string, port: number) => {
    await api.probeManualPeer(ip, port);
    await refreshPeers();
  };

  return (
    <div className="relative flex h-screen flex-col overflow-hidden bg-[#F8F9FA] text-zinc-900 dark:bg-[#09090B] dark:text-zinc-100">
      <TitleBar
        step={step}
        canGoBack={step === 2 || step === 3}
        onBack={handleBack}
        theme={theme}
        onToggleTheme={toggleTheme}
        deviceInfo={deviceInfo}
        includeMockPeers={includeMockPeers}
        onToggleMockPeers={setIncludeMockPeers}
        recoverySteps={recoverySteps}
        onDismissRecovery={() => setRecoverySteps([])}
      />

      <main className="relative flex-1 min-h-0 overflow-hidden">
        <AnimatePresence mode="wait" custom={direction}>
          <motion.div
            key={`${step}-${role ?? 'none'}`}
            custom={direction}
            variants={slideVariants}
            initial="enter"
            animate="center"
            exit="exit"
            transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
            className="h-full w-full"
          >
            {step === 1 && <RoleSelect onSelectRole={handleSelectRole} />}

            {step === 2 && role && (
              <Pairing
                role={role}
                deviceInfo={deviceInfo}
                senderPin={senderPin}
                pairRequested={pairRequested}
                peers={peers}
                onRefreshPeers={refreshPeers}
                onProbeManualPeer={handleProbeManualPeer}
                onSenderMockPaired={() => {
                  setDirection(1);
                  setStep(3);
                }}
                onReceiverPaired={(peer, mf) => {
                  setConnectedPeer(peer);
                  setManifest(mf);
                  setDirection(1);
                  setStep(3);
                }}
              />
            )}

            {step === 3 && role && (
              <DataSelection
                role={role}
                deviceInfo={deviceInfo}
                connectedPeer={connectedPeer}
                manifest={manifest}
                onManifestUpdated={setManifest}
                onStartTransfer={({ manifest: mf, totalBytes }) => {
                  if (mf) setManifest(mf);
                  setTotalBytesHint(totalBytes);
                  setProgress(null);
                  setFailedFiles([]);
                  setLogs([]);
                  setSpeedSamples([]);
                  receiverCleanedRef.current = false;
                  setDirection(1);
                  setStep(4);
                }}
              />
            )}

            {step === 4 && role && (
              <TransferMonitor
                role={role}
                progress={progress}
                totalBytesHint={totalBytesHint}
                logs={logs}
                speedSamples={speedSamples}
                onSenderStopped={() => {
                  setDirection(1);
                  setStep(5);
                }}
              />
            )}

            {step === 5 && role && (
              <Completed
                role={role}
                progress={progress}
                failedFiles={failedFiles}
                onRetrySuccess={(remaining) => {
                  setFailedFiles(remaining);
                  if (remaining.length === 0 && !receiverCleanedRef.current) {
                    receiverCleanedRef.current = true;
                    api.receiverFinishAndCleanup(false).catch(() => {});
                  }
                }}
                onFinish={resetToHome}
              />
            )}
          </motion.div>
        </AnimatePresence>
      </main>

      {deviceInfo?.isMockPlatform && (
        <div className="pointer-events-none fixed bottom-2.5 left-3.5 z-10 flex items-center gap-1.5 text-[10px] text-zinc-400 dark:text-zinc-600">
          <span className="h-1.5 w-1.5 rounded-full bg-zinc-400/70 dark:bg-zinc-600" />
          <span>Mock Mode</span>
        </div>
      )}
    </div>
  );
}

export default App;
