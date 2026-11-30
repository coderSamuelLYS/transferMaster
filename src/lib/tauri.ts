import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type {
  AppRole,
  DiskSpaceInfo,
  FailedFileItem,
  FinishResponse,
  LocalDeviceInfo,
  LogLineEvent,
  PairedEvent,
  PairRequestedEvent,
  PairRequestResponse,
  PairVerifyResponse,
  PeerInfo,
  PresetFolder,
  ReceiverManifestSummary,
  ScanProgressEvent,
  SelectedFolder,
  SenderSessionStatus,
  TransferProgressEvent,
} from '../types';

export const api = {
  getLocalDeviceInfo: () => invoke<LocalDeviceInfo>('get_local_device_info'),
  getRecoveryNotice: () => invoke<string[]>('get_recovery_notice'),
  setRole: (role: AppRole) => invoke<void>('set_role', { role }),
  getDiscoveredPeers: (includeMock: boolean) =>
    invoke<PeerInfo[]>('get_discovered_peers', { includeMock }),
  probeManualPeer: (ip: string, port: number) =>
    invoke<PeerInfo>('probe_manual_peer', { ip, port }),
  getSmartPresets: () => invoke<PresetFolder[]>('get_smart_presets'),
  scanSelectedFolders: (folders: SelectedFolder[], excludeDirs: string[]) =>
    invoke<SelectedFolder[]>('scan_selected_folders', { folders, excludeDirs }),
  requestAdminElevation: () => invoke<void>('request_admin_elevation'),
  senderStartSharing: (folders: SelectedFolder[], excludeDirs: string[]) =>
    invoke<SenderSessionStatus>('sender_start_sharing', { folders, excludeDirs }),
  senderSimulatePairRequest: () => invoke<void>('sender_simulate_pair_request'),
  senderStopAndCleanup: () => invoke<string[]>('sender_stop_and_cleanup'),
  senderGetStatus: () => invoke<SenderSessionStatus>('sender_get_status'),

  receiverRequestPair: (peerIp: string, peerPort: number, isMock: boolean) =>
    invoke<PairRequestResponse>('receiver_request_pair', { peerIp, peerPort, isMock }),
  receiverVerifyPair: (
    peerIp: string,
    peerPort: number,
    pairId: string,
    saltHex: string,
    pin: string,
    isMock: boolean,
  ) =>
    invoke<PairVerifyResponse>('receiver_verify_pair', {
      peerIp,
      peerPort,
      pairId,
      saltHex,
      pin,
      isMock,
    }),
  receiverFetchManifest: (peerIp: string, peerPort: number, isMock: boolean) =>
    invoke<ReceiverManifestSummary>('receiver_fetch_manifest', { peerIp, peerPort, isMock }),
  receiverCheckDiskSpace: (targetPath: string, requiredBytes: number) =>
    invoke<DiskSpaceInfo>('receiver_check_disk_space', { targetPath, requiredBytes }),
  receiverStartTransfer: (targetRoot: string) =>
    invoke<void>('receiver_start_transfer', { targetRoot }),
  receiverPauseTransfer: () => invoke<void>('receiver_pause_transfer'),
  receiverResumeTransfer: () => invoke<void>('receiver_resume_transfer'),
  receiverCancelTransfer: () => invoke<void>('receiver_cancel_transfer'),
  receiverRetryFailed: (failedItems: FailedFileItem[]) =>
    invoke<FailedFileItem[]>('receiver_retry_failed', { failedItems }),
  receiverFinishAndCleanup: (cancelled: boolean) =>
    invoke<FinishResponse>('receiver_finish_and_cleanup', { cancelled }),

  pickDirectory: async (title: string): Promise<string | null> => {
    const selected = await open({
      directory: true,
      multiple: false,
      title,
    });
    return typeof selected === 'string' ? selected : null;
  },
};

export const events = {
  onScanProgress: (cb: (ev: ScanProgressEvent) => void): Promise<UnlistenFn> =>
    listen<ScanProgressEvent>('scan:progress', (e) => cb(e.payload)),
  onTransferProgress: (cb: (ev: TransferProgressEvent) => void): Promise<UnlistenFn> =>
    listen<TransferProgressEvent>('transfer:progress', (e) => cb(e.payload)),
  onTransferLog: (cb: (ev: LogLineEvent) => void): Promise<UnlistenFn> =>
    listen<LogLineEvent>('transfer:log', (e) => cb(e.payload)),
  onSenderPairRequested: (cb: (ev: PairRequestedEvent) => void): Promise<UnlistenFn> =>
    listen<PairRequestedEvent>('sender:pair_requested', (e) => cb(e.payload)),
  onSenderPinUpdated: (cb: (pin: string) => void): Promise<UnlistenFn> =>
    listen<string>('sender:pin_updated', (e) => cb(e.payload)),
  onSenderPaired: (cb: (ev: PairedEvent) => void): Promise<UnlistenFn> =>
    listen<PairedEvent>('sender:paired', (e) => cb(e.payload)),
  onSenderReceiverProgress: (cb: (ev: TransferProgressEvent) => void): Promise<UnlistenFn> =>
    listen<TransferProgressEvent>('sender:receiver_progress', (e) => cb(e.payload)),
  onSenderFinished: (cb: (steps: string[]) => void): Promise<UnlistenFn> =>
    listen<string[]>('sender:finished', (e) => cb(e.payload)),
};
