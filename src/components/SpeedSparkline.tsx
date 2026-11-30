import type { SpeedSample } from '../types';

export interface SparklineProps {
  samples: SpeedSample[];
}

export function SpeedSparkline({ samples }: SparklineProps) {
  const width = 600;
  const height = 84;
  const padY = 8;
  const plotH = height - padY * 2;
  const windowSlots = 60;
  const visible = samples.slice(-windowSlots);

  const maxBps = Math.max(20 * 1024 * 1024, ...visible.map((s) => s.bps * 1.15));

  const points = visible.map((s, idx) => {
    const x =
      visible.length <= 1
        ? width
        : ((idx + (windowSlots - visible.length)) / (windowSlots - 1)) * width;
    const ratio = Math.min(1, Math.max(0, s.bps / maxBps));
    const y = padY + plotH - ratio * plotH;
    return { x, y };
  });

  const linePath =
    points.length > 0
      ? points.map((p, i) => `${i === 0 ? 'M' : 'L'} ${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join(' ')
      : '';

  const areaPath =
    points.length > 1
      ? `${linePath} L ${points[points.length - 1].x.toFixed(1)} ${height} L ${points[0].x.toFixed(1)} ${height} Z`
      : '';

  const lastPoint = points[points.length - 1];

  return (
    <svg
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      className="h-[72px] w-full overflow-visible select-none"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id="transferMasterSparkFill" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="currentColor" stopOpacity="0.12" />
          <stop offset="100%" stopColor="currentColor" stopOpacity="0.0" />
        </linearGradient>
      </defs>

      {areaPath && (
        <path
          d={areaPath}
          fill="url(#transferMasterSparkFill)"
          className="text-zinc-900 dark:text-zinc-100"
        />
      )}

      {linePath && (
        <path
          d={linePath}
          fill="none"
          stroke="currentColor"
          strokeWidth="1.75"
          strokeLinejoin="round"
          strokeLinecap="round"
          className="text-zinc-900 dark:text-zinc-100"
        />
      )}

      {lastPoint && (
        <circle
          cx={lastPoint.x}
          cy={lastPoint.y}
          r="3"
          className="fill-zinc-900 dark:fill-zinc-100"
        />
      )}
    </svg>
  );
}
