export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / 1024 ** idx;
  return `${value >= 100 || idx === 0 ? value.toFixed(0) : value >= 10 ? value.toFixed(1) : value.toFixed(2)} ${units[idx]}`;
}

export function formatSpeed(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return '0.0 MB/s';
  const mbps = bps / (1024 * 1024);
  if (mbps < 1) {
    return `${(bps / 1024).toFixed(0)} KB/s`;
  }
  return `${mbps >= 100 ? mbps.toFixed(0) : mbps.toFixed(1)} MB/s`;
}

export function splitSpeedValue(bps: number): { value: string; unit: string } {
  if (!Number.isFinite(bps) || bps <= 0) return { value: '0.0', unit: 'MB/s' };
  const mbps = bps / (1024 * 1024);
  if (mbps < 1) {
    return { value: (bps / 1024).toFixed(0), unit: 'KB/s' };
  }
  return { value: mbps.toFixed(1), unit: 'MB/s' };
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return '计算中';
  }
  if (seconds === 0) return '00:00';
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = Math.floor(seconds % 60);
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

export function formatEtaZh(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return '计算中';
  }
  if (seconds === 0) return '即将完成';
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = Math.floor(seconds % 60);
  if (h > 0) return `剩余 ${h} 小时 ${m} 分`;
  if (m > 0) return `剩余 ${m} 分 ${s} 秒`;
  return `剩余 ${s} 秒`;
}

export function formatDurationZh(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '1 秒内';
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = Math.floor(seconds % 60);
  if (h > 0) return `${h} 小时 ${m} 分`;
  if (m > 0) return `${m} 分 ${s} 秒`;
  return `${s} 秒`;
}

export function formatCount(n: number): string {
  return new Intl.NumberFormat('zh-CN').format(Math.max(0, Math.round(n)));
}

export function middleTruncatePath(path: string, maxLen = 64): string {
  if (!path || path.length <= maxLen) return path;
  const head = Math.floor(maxLen * 0.42);
  const tail = maxLen - head - 3;
  return `${path.slice(0, head)}...${path.slice(path.length - tail)}`;
}

export function isValidIpv4(ip: string): boolean {
  const parts = ip.trim().split('.');
  if (parts.length !== 4) return false;
  return parts.every((p) => /^\d{1,3}$/.test(p) && Number(p) >= 0 && Number(p) <= 255);
}
