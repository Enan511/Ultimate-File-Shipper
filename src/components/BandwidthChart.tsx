import { useId } from 'react';
import { ArrowUpRight, Radio } from 'lucide-react';

export default function BandwidthChart({
  samples,
  online,
  bandwidth,
  total,
}: {
  samples: number[];
  online: boolean;
  bandwidth: number;
  total: string;
}) {
  const id = useId().replace(/:/g, '');
  const top = Math.max(10, ...samples.map((value) => value / 1e6)) * 1.2;
  const width = 760,
    height = 145;
  const points = samples.map((value, i) => [
    (i * width) / Math.max(samples.length - 1, 1),
    height - (value / 1e6 / top) * (height - 15),
  ]);
  const line = points
    .map(([x, y], i) => `${i ? 'L' : 'M'}${x.toFixed(2)},${y.toFixed(2)}`)
    .join(' ');
  const area = `${line} L${width},${height} L0,${height} Z`;
  const hasData = samples.some((value) => value > 0);
  return (
    <section className="panel traffic-panel">
      <div className="panel-heading">
        <div>
          <span className="panel-title">
            Transfer activity{' '}
            <span className="live-label">
              <i /> LIVE
            </span>
          </span>
          <p>Your network, in motion.</p>
        </div>
        <span className="select-chip">
          Last 60 seconds <span>⌄</span>
        </span>
      </div>
      <div className="traffic-numbers">
        <span>
          {(bandwidth / 1e6).toFixed(1)}
          <small>MB/s</small>
        </span>
        <span className="traffic-total">
          <ArrowUpRight size={14} /> {total} delivered
        </span>
      </div>
      <div className="chart">
        <div className="chart-labels">
          <span>{top.toFixed(0)}</span>
          <span>{(top / 2).toFixed(0)}</span>
          <span>0</span>
        </div>
        <div className="chart-plot">
          <svg
            viewBox={`0 0 ${width} ${height}`}
            preserveAspectRatio="none"
            role="img"
            aria-label="Live bandwidth over the last 60 seconds"
          >
            <defs>
              <linearGradient id={`fill-${id}`} x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="#00F59B" stopOpacity="0.22" />
                <stop offset="100%" stopColor="#00F59B" stopOpacity="0.005" />
              </linearGradient>
              <filter id={`glow-${id}`}>
                <feGaussianBlur stdDeviation="2" />
              </filter>
            </defs>
            {[0, 0.5, 1].map((value) => (
              <line
                key={value}
                x1="0"
                y1={height * value}
                x2={width}
                y2={height * value}
                stroke="#ffffff0a"
                strokeDasharray="3 6"
              />
            ))}
            {hasData && <path d={area} fill={`url(#fill-${id})`} />}
            <path
              d={line}
              fill="none"
              stroke="#00F59B"
              strokeWidth="2"
              vectorEffect="non-scaling-stroke"
              strokeLinejoin="round"
            />
            <circle cx={width} cy={points.at(-1)?.[1] || height} r="3" fill="#00F59B" />
          </svg>
          {!hasData && (
            <div className="chart-empty">
              <Radio size={19} />
              <span>
                {online ? 'Ready for your first delivery' : 'A little quiet. In a good way.'}
              </span>
              <small>
                {online
                  ? 'Transfer activity will appear here in real time.'
                  : 'Start your server to bring your network to life.'}
              </small>
            </div>
          )}
          <div className="chart-times">
            <span>60s ago</span>
            <span>45s</span>
            <span>30s</span>
            <span>15s</span>
            <span>Now</span>
          </div>
        </div>
      </div>
    </section>
  );
}
