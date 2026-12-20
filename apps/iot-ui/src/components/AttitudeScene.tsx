import { useEffect, useRef, useState } from 'react';
import {
  BOARD_AXES,
  matrix3d,
  projectVector,
  quatFromTilt,
  quatNormalize,
  rotateVector,
  slerp,
  type Quat,
} from '../attitude';

function reducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    window.matchMedia?.('(prefers-reduced-motion: reduce)').matches === true
  );
}

const AXIS_COLORS = {
  x: 'var(--deck-accent)',
  y: 'var(--deck-warn)',
  z: 'var(--deck-info)',
} as const;

const PINS = Array.from({ length: 7 }, (_, index) => index);

/** CSS 3D dev-board frame driven by slerped quaternions; yaw is relative and drifts. */
export function AttitudeScene({
  tilt,
  label,
  compact = false,
}: {
  tilt: readonly number[];
  label: string;
  compact?: boolean;
}) {
  const target = quatFromTilt([tilt[0] ?? 0, tilt[1] ?? 0, tilt[2] ?? 0]);
  const current = useRef<Quat>(target);
  const goal = useRef<Quat>(target);
  const [shown, setShown] = useState<Quat>(target);
  const frame = useRef<number | undefined>(undefined);

  goal.current = target;

  useEffect(() => {
    const to = goal.current;
    if (reducedMotion()) {
      current.current = to;
      setShown(to);
      return;
    }
    let running = true;
    const step = () => {
      if (!running) {
        return;
      }
      const next = slerp(current.current, goal.current, 0.25);
      current.current = next;
      setShown(next);
      const delta =
        Math.abs(next[0] - goal.current[0]) +
        Math.abs(next[1] - goal.current[1]) +
        Math.abs(next[2] - goal.current[2]) +
        Math.abs(next[3] - goal.current[3]);
      if (delta > 1e-4) {
        frame.current = window.requestAnimationFrame(step);
      } else {
        current.current = goal.current;
        setShown(goal.current);
      }
    };
    frame.current = window.requestAnimationFrame(step);
    return () => {
      running = false;
      if (frame.current !== undefined) {
        window.cancelAnimationFrame(frame.current);
      }
    };
  }, [target[0], target[1], target[2], target[3]]);

  const stable = quatNormalize(shown);
  const projected = BOARD_AXES.map((axis) => {
    const rotated = rotateVector(stable, axis.vector);
    const [x, y] = projectVector(rotated);
    return { ...axis, x, y, color: AXIS_COLORS[axis.id] };
  });
  const cx = 120;
  const cy = 80;
  const worldLength = 48;
  const scale = 54;

  return (
    <div
      className={`attitude-scene${compact ? ' is-compact' : ''}`}
      aria-label={label}
      role="img"
    >
      <div className="attitude-stage" style={{ transform: matrix3d(stable) }}>
        <div className="attitude-face attitude-front">
          <div className="attitude-screen">
            <span className="attitude-screen-page" />
          </div>
          <span className="attitude-silk">ESP32-S3</span>
          <span className="attitude-front-mark">FRONT</span>
        </div>
        <div className="attitude-face attitude-back" />
        <div className="attitude-face attitude-left">
          <div className="attitude-pins">
            {PINS.map((pin) => (
              <i key={pin} />
            ))}
          </div>
        </div>
        <div className="attitude-face attitude-right">
          <span className="attitude-usb" />
        </div>
        <div className="attitude-face attitude-top" />
        <div className="attitude-face attitude-bottom" />
      </div>
      {compact ? null : (
        <svg className="attitude-axes" viewBox="0 0 240 160" aria-hidden>
          {BOARD_AXES.map((axis) => {
            const [x, y] = projectVector(axis.vector);
            return (
              <g key={`world-${axis.id}`}>
                <line
                  x1={cx}
                  y1={cy}
                  x2={cx + x * worldLength}
                  y2={cy + y * worldLength}
                  className="attitude-axis-world"
                />
                <text
                  x={cx + x * (worldLength + 9)}
                  y={cy + y * (worldLength + 9) + 3}
                  textAnchor="middle"
                  className="attitude-axis-label attitude-world-label"
                >
                  {axis.label}
                </text>
              </g>
            );
          })}
          {projected.map((axis) => (
            <g key={`body-${axis.id}`}>
              <line
                x1={cx}
                y1={cy}
                x2={cx + axis.x * scale}
                y2={cy + axis.y * scale}
                stroke={axis.color}
                className="attitude-axis-body"
              />
              <circle cx={cx + axis.x * scale} cy={cy + axis.y * scale} r="2.5" fill={axis.color} />
              <text
                x={cx + axis.x * (scale + 9)}
                y={cy + axis.y * (scale + 9) + 3}
                textAnchor="middle"
                fill={axis.color}
                className="attitude-axis-label"
              >
                {axis.label}
              </text>
            </g>
          ))}
        </svg>
      )}
    </div>
  );
}
