export type AppRole = 'idle' | 'sender' | 'receiver';

export type TransferStatus =
  | 'idle'
  | 'preparing'
  | 'connecting'
  | 'running'
  | 'paused'
  | 'retrying'
  | 'completed'
  | 'cancelled'
  | 'failed';

export interface LocalDeviceInfo {
  deviceId: string;
  hostname: string;
  ip: string;
  controlPort: number;
  os: string;
  isMockPlatform: boolean;
  isAdmin: boolean;
  version: string;
  runningConflictingApps: string[];
  initialRole?: AppRole | null;
}

export interface PeerInfo {
  deviceId: string;
  hostname: string;
  ip: string;
  controlPort: number;
  role: AppRole;
  version: string;
  os: string;
  isMock: boolean;
  lastSeenMs: number;
}

export interface PresetFolder {
  id: string;
  name: string;
  category: 'system' | 'app' | 'custom';
  path: string;
  exists: boolean;
  estimatedHint: string | null;
  selected: boolean;
  isMock: boolean;
}

export interface SelectedFolder {
  id: string;
  name: string;
  path: string;
  shareName?: string | null;
  fileCount: number;
  totalBytes: number;
}

export interface ScanProgressEvent {
  scanning: boolean;
  currentPath: string;
  filesFound: number;
  bytesFound: number;
  folders: SelectedFolder[];
}

export interface PairRequestResponse {
  pairId: string;
  saltHex: string;
  senderHostname: string;
  expiresInSecs: number;
}

export interface PairVerifyResponse {
  sessionToken: string;
  senderHostname: string;
  expiresAtMs: number;
}

export interface SmbShareSpec {
  shareName: string;
  folderName: string;
  sourcePath: string;
  fileCount: number;
  totalBytes: number;
}

export interface ReceiverManifestSummary {
  ready: boolean;
  senderHostname: string;
  folders: SmbShareSpec[];
  totalFiles: number;
  totalBytes: number;
  excludeDirs: string[];
  defaultTargetRoot: string;
}

export interface FailedFileItem {
  relativePath: string;
  sourcePath: string;
  targetPath: string;
  shareName: string;
  errorCode: number | null;
  reason: string;
}

export interface LogLineEvent {
  timestamp: string;
  level: 'info' | 'warn' | 'error' | string;
  message: string;
}

export interface TransferProgressEvent {
  status: TransferStatus;
  totalBytes: number;
  transferredBytes: number;
  totalFiles: number;
  transferredFiles: number;
  speedBps: number;
  avgSpeedBps: number;
  etaSeconds: number | null;
  currentFile: string;
  elapsedSeconds: number;
  failedFiles: FailedFileItem[];
  cleanupVerified: boolean;
  errorMessage: string | null;
}

export interface DiskSpaceInfo {
  targetPath: string;
  availableBytes: number;
  totalBytes: number;
  sufficient: boolean;
}

export interface SenderSessionStatus {
  active: boolean;
  isAdmin: boolean;
  phase: string;
  pendingPin: string | null;
  pendingPeerHostname: string | null;
  pendingPeerIp: string | null;
  pairedPeer: string | null;
  tempUsername: string | null;
  activeShares: string[];
  firewallRule: string | null;
  receiverProgress: TransferProgressEvent | null;
  cleanupSteps: string[];
}

export interface PairRequestedEvent {
  pairId: string;
  pin: string;
  peerHostname: string;
  peerIp: string;
}

export interface PairedEvent {
  peerHostname: string;
  peerIp: string;
}

export interface FinishResponse {
  cleaned: boolean;
  steps: string[];
}

export interface SpeedSample {
  t: number;
  bps: number;
}
