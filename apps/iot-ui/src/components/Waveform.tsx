import { useEffect, useId, useRef, useState, type ReactElement } from 'react';
import { useTranslation } from 'react-i18next';
import type { FileAnalysis } from '../media';
import type { MediaController } from '../mediaController';

export type LiveWaveformVariant = 'spectrum' | 'oscilloscope' | 'blocks' | 'dots' | 'ribbon';
export type WaveformVariant = LiveWaveformVariant | 'pulse' | 'wave';
export type WaveformStyle = WaveformVariant | 'off';

export const WAVEFORM_STYLE_KEY = 'vanling.waveform-style';
export const WAVEFORM_STYLES: readonly WaveformStyle[] = [
  'off',
  'spectrum',
  'oscilloscope',
  'blocks',
  'dots',
  'ribbon',
  'pulse',
  'wave',
];
const LIVE_WAVEFORMS: readonly LiveWaveformVariant[] = [
  'spectrum',
  'oscilloscope',
  'blocks',
  'dots',
  'ribbon',
];

export function isLiveWaveform(
  value: WaveformStyle | WaveformVariant,
): value is LiveWaveformVariant {
  return (LIVE_WAVEFORMS as readonly string[]).includes(value);
}

/** Saved style, defaulting to the live spectrum; retired bars/mirror fall back to it. */
export function readWaveformStyle(): WaveformStyle {
  try {
    const stored = localStorage.getItem(WAVEFORM_STYLE_KEY);
    return WAVEFORM_STYLES.includes(stored as WaveformStyle)
      ? (stored as WaveformStyle)
      : 'spectrum';
  } catch {
    return 'spectrum';
  }
}

export function saveWaveformStyle(style: WaveformStyle): void {
  try {
    localStorage.setItem(WAVEFORM_STYLE_KEY, style);
  } catch {
    // Storage may be unavailable; keep the in-memory choice.
  }
}

const WIDTH = 160;
const HEIGHT = 32;
const EMPTY_ANALYSIS: FileAnalysis = {
  spectrum: new Array<number>(32).fill(0),
  wave: new Array<number>(64).fill(0),
  level: 0,
};

function clamp(value: number, min = 0, max = 1): number {
  return Math.max(min, Math.min(max, value));
}

function smoothLine(points: Array<{ x: number; y: number }>): string {
  if (points.length === 0) {
    return '';
  }
  const first = points[0]!;
  let path = `M${first.x} ${first.y}`;
  for (let index = 1; index < points.length - 1; index += 1) {
    const current = points[index]!;
    const next = points[index + 1]!;
    path += ` Q${current.x} ${current.y} ${(current.x + next.x) / 2} ${(current.y + next.y) / 2}`;
  }
  const last = points[points.length - 1]!;
  return `${path} L${last.x} ${last.y}`;
}

function smoothSpectrum(previous: readonly number[], next: readonly number[]): number[] {
  return next.map((value, index) => {
    const prior = previous[index] ?? 0;
    const factor = value > prior ? 0.55 : 0.16;
    return prior + (value - prior) * factor;
  });
}

/** Peak-normalised PCM waveform; static styles use `values`, live styles use `analysis`. */
export function FileWaveform({
  values = [],
  variant = 'wave',
  progress,
  level = 0,
  active = false,
  analysis,
  peaks = [],
  className,
}: {
  values?: readonly number[];
  variant?: WaveformVariant;
  progress?: number;
  /** Real RMS level (0–1) under the playhead; drives the live cursor capsule of `pulse`. */
  level?: number;
  active?: boolean;
  analysis?: FileAnalysis;
  /** Smoothed per-band peaks for the `blocks` peak caps. */
  peaks?: readonly number[];
  className?: string;
}) {
  const { t } = useTranslation();
  const clipId = `waveform-clip-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;
  const live = isLiveWaveform(variant);
  if (!live && values.length === 0) {
    return null;
  }

  const clamped = progress === undefined ? 100 : clamp(progress, 0, 100);
  const played = progress === undefined ? values.length : (clamped / 100) * values.length;
  const cursor = (clamped / 100) * WIDTH;
  const liveHeight =
    variant === 'pulse' && active ? Math.max(1, clamp(level) * (HEIGHT - 2)) : 0;

  const points = values.map((value, index) => {
    const magnitude = clamp(value);
    const half = Math.max(0.6, magnitude * (HEIGHT / 2 - 1));
    return {
      x: ((index + 0.5) / values.length) * WIDTH,
      top: HEIGHT / 2 - half,
      bottom: HEIGHT / 2 + half,
      magnitude,
    };
  });
  const slot = values.length > 0 ? WIDTH / values.length : WIDTH;
  const pulseGap = 1;
  const pulseBar = Math.max(1, slot - pulseGap);

  const renderStatic = () => {
    if (variant === 'pulse') {
      return values.map((_, index) => {
        const barHeight = Math.max(1, points[index]!.magnitude * (HEIGHT - 2));
        return (
          <rect
            key={index}
            x={index * (pulseBar + pulseGap)}
            y={HEIGHT - barHeight}
            width={pulseBar}
            height={barHeight}
            rx={0.5}
            fill={index < played ? 'var(--deck-accent)' : 'var(--deck-line-strong)'}
          />
        );
      });
    }
    const top = points.map((point) => ({ x: point.x, y: point.top }));
    const bottom = points.map((point) => ({ x: point.x, y: point.bottom })).reverse();
    const shape = `${smoothLine(top)} ${smoothLine(bottom).replace(/^M/, 'L')} Z`;
    return (
      <>
        {progress !== undefined ? (
          <defs>
            <clipPath id={clipId}>
              <rect x="0" y="0" width={cursor} height={HEIGHT} />
            </clipPath>
          </defs>
        ) : null}
        <path
          d={shape}
          fill={progress === undefined ? 'var(--deck-accent)' : 'var(--deck-line-strong)'}
        />
        {progress !== undefined ? (
          <path d={shape} fill="var(--deck-accent)" clipPath={`url(#${clipId})`} />
        ) : null}
      </>
    );
  };

  const renderLive = () => {
    const spectrum =
      analysis && analysis.spectrum.length > 0
        ? analysis.spectrum
        : new Array<number>(32).fill(0);
    const wave =
      analysis && analysis.wave.length > 0 ? analysis.wave : new Array<number>(64).fill(0);

    if (variant === 'spectrum') {
      const bandSlot = WIDTH / spectrum.length;
      const bar = Math.max(0.8, bandSlot - bandSlot * 0.36);
      return spectrum.map((value, index) => {
        const magnitude = clamp(value);
        const barHeight = Math.max(1, magnitude * (HEIGHT - 2));
        return (
          <rect
            key={index}
            x={index * bandSlot + (bandSlot - bar) / 2}
            y={HEIGHT - barHeight}
            width={bar}
            height={barHeight}
            rx={Math.min(bar / 2, barHeight / 2)}
            fill="var(--deck-accent)"
            fillOpacity={magnitude > 0.02 ? 0.45 + 0.55 * magnitude : 0.18}
          />
        );
      });
    }

    if (variant === 'blocks') {
      const rows = 8;
      const rowGap = 1.1;
      const rowHeight = (HEIGHT - rowGap * (rows - 1)) / rows;
      const bandSlot = WIDTH / spectrum.length;
      const bar = Math.max(0.8, bandSlot * 0.62);
      const cells: ReactElement[] = [];
      spectrum.forEach((value, band) => {
        const magnitude = clamp(value);
        const lit = Math.min(rows, Math.round(magnitude * rows));
        const x = band * bandSlot + (bandSlot - bar) / 2;
        for (let row = 0; row < lit; row += 1) {
          cells.push(
            <rect
              key={`${band}-${row}`}
              x={x}
              y={HEIGHT - (row + 1) * rowHeight - row * rowGap}
              width={bar}
              height={rowHeight}
              rx={0.35}
              fill="var(--deck-accent)"
            />,
          );
        }
        const peak = clamp(peaks[band] ?? 0);
        const capRow = Math.min(rows - 1, Math.max(0, Math.ceil(peak * rows) - 1));
        if (peak > 0.04 && capRow >= lit) {
          cells.push(
            <rect
              key={`${band}-peak`}
              x={x}
              y={HEIGHT - (capRow + 1) * rowHeight - capRow * rowGap}
              width={bar}
              height={rowHeight}
              rx={0.35}
              fill="var(--deck-warn)"
              fillOpacity={0.8}
            />,
          );
        }
      });
      return cells;
    }

    if (variant === 'dots') {
      const rows = 6;
      const bandSlot = WIDTH / spectrum.length;
      const rowSlot = (HEIGHT - 2) / rows;
      const radius = Math.max(0.55, Math.min(1.1, Math.min(bandSlot, rowSlot) * 0.32));
      const dots: ReactElement[] = [];
      spectrum.forEach((value, band) => {
        const magnitude = clamp(value);
        const cx = (band + 0.5) * bandSlot;
        for (let row = 0; row < rows; row += 1) {
          const lit = magnitude * rows > row + 0.15;
          dots.push(
            <circle
              key={`${band}-${row}`}
              cx={cx}
              cy={HEIGHT - 1 - row * rowSlot - rowSlot / 2}
              r={radius}
              fill={lit ? 'var(--deck-accent)' : 'var(--deck-line-strong)'}
              fillOpacity={lit ? 0.95 : 0.25}
            />,
          );
        }
      });
      return dots;
    }

    if (variant === 'oscilloscope') {
      const midline = HEIGHT / 2;
      const amplitude = HEIGHT / 2 - 2;
      const last = Math.max(1, wave.length - 1);
      const trace = wave
        .map((value, index) => {
          const x = (index / last) * WIDTH;
          const y = midline - clamp(value, -1, 1) * amplitude;
          return `${index === 0 ? 'M' : 'L'}${x.toFixed(2)} ${y.toFixed(2)}`;
        })
        .join(' ');
      return (
        <>
          <line
            x1="0"
            x2={WIDTH}
            y1={midline}
            y2={midline}
            stroke="var(--deck-line-strong)"
            strokeWidth="0.8"
            strokeOpacity="0.4"
          />
          <path
            d={trace}
            fill="none"
            stroke="var(--deck-accent)"
            strokeWidth="2.8"
            strokeOpacity="0.16"
            strokeLinejoin="round"
            strokeLinecap="round"
          />
          <path
            d={trace}
            fill="none"
            stroke="var(--deck-accent)"
            strokeWidth="1.15"
            strokeLinejoin="round"
            strokeLinecap="round"
          />
        </>
      );
    }

    const midline = HEIGHT / 2;
    const amplitude = HEIGHT / 2 - 2;
    const last = Math.max(1, wave.length - 1);
    const layers = [
      { scale: 1, opacity: 0.9, width: 1.25 },
      { scale: 0.68, opacity: 0.5, width: 1 },
      { scale: 0.38, opacity: 0.28, width: 0.85 },
    ];
    return layers.map((layer, layerIndex) => {
      const path = smoothLine(
        wave.map((value, index) => ({
          x: (index / last) * WIDTH,
          y: midline - clamp(value, -1, 1) * layer.scale * amplitude,
        })),
      );
      return (
        <path
          key={layerIndex}
          d={path}
          fill="none"
          stroke="var(--deck-accent)"
          strokeWidth={layer.width}
          strokeOpacity={layer.opacity}
          strokeLinejoin="round"
          strokeLinecap="round"
        />
      );
    });
  };

  return (
    <svg
      className={className ? `task-waveform ${className}` : 'task-waveform'}
      viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
      preserveAspectRatio="none"
      role="img"
      aria-label={t('tasks.waveform')}
    >
      {live ? renderLive() : renderStatic()}
      {!live && progress !== undefined ? (
        <line
          className="task-waveform-playhead"
          x1={cursor}
          x2={cursor}
          y1="1"
          y2={HEIGHT - 1}
          stroke="var(--deck-ink)"
          strokeWidth="1.2"
          strokeLinecap="round"
        />
      ) : null}
      {liveHeight > 0 ? (
        <rect
          className="task-waveform-level"
          x={cursor - 1.5}
          y={(HEIGHT - liveHeight) / 2}
          width="3"
          height={liveHeight}
          rx="1.5"
          fill="var(--deck-accent)"
        />
      ) : null}
    </svg>
  );
}

/** Runs the real PCM analysis at the playhead and feeds it to `FileWaveform`. */
export function LiveFileWaveform({
  controller,
  variant,
  playing,
  position,
  total,
  className,
}: {
  controller: MediaController;
  variant: LiveWaveformVariant;
  playing: boolean;
  position: number;
  total: number;
  className?: string;
}) {
  const [frame, setFrame] = useState<FileAnalysis>(EMPTY_ANALYSIS);
  const [peaks, setPeaks] = useState<readonly number[]>([]);
  const smoothed = useRef<number[]>([]);
  const peakRef = useRef<number[]>([]);

  useEffect(() => {
    if (!playing) {
      return;
    }
    let frameId = 0;
    let lastPaint = 0;
    const tick = (now: number) => {
      frameId = requestAnimationFrame(tick);
      if (now - lastPaint < 30) {
        return;
      }
      lastPaint = now;
      const raw = controller.fileAnalysis();
      if (!raw) {
        return;
      }
      const spectrum = smoothSpectrum(smoothed.current, raw.spectrum);
      smoothed.current = spectrum;
      const nextPeaks = raw.spectrum.map((value, index) => {
        const peak = peakRef.current[index] ?? 0;
        return Math.max(value, Math.max(0, peak - 0.012));
      });
      peakRef.current = nextPeaks;
      setFrame({ spectrum, wave: raw.wave, level: raw.level });
      setPeaks(nextPeaks);
    };
    frameId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frameId);
  }, [controller, playing]);

  useEffect(() => {
    if (playing) {
      return;
    }
    if (total === 0 || position === 0) {
      smoothed.current = [];
      peakRef.current = [];
      setFrame(EMPTY_ANALYSIS);
      setPeaks([]);
      return;
    }
    const raw = controller.fileAnalysis();
    if (!raw) {
      setFrame(EMPTY_ANALYSIS);
      setPeaks([]);
      return;
    }
    smoothed.current = raw.spectrum;
    peakRef.current = raw.spectrum;
    setFrame(raw);
    setPeaks(raw.spectrum);
  }, [controller, playing, position, total]);

  return (
    <FileWaveform
      variant={variant}
      values={[]}
      analysis={frame}
      peaks={peaks}
      className={className}
    />
  );
}
