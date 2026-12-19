import { Badge, Group, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { BACKED, type DeviceState } from '../schemas';
import { AttitudeScene } from './AttitudeScene';

/** Lightweight six-axis glyph for cards; the full 3D scene lives in the attitude panel. */
function AttitudeGlyph({ tilt, label }: { tilt: readonly number[]; label: string }) {
  const roll = (tilt[0] ?? 0) / 10;
  const pitch = (tilt[1] ?? 0) / 10;
  const yaw = (tilt[2] ?? 0) / 10;
  const shift = Math.max(-5, Math.min(5, pitch / 10));
  return (
    <svg
      className="attitude-glyph"
      viewBox="0 0 96 64"
      role="img"
      aria-label={label}
      data-roll={roll.toFixed(1)}
      data-pitch={pitch.toFixed(1)}
      data-yaw={yaw.toFixed(1)}
    >
      <g transform={`rotate(${roll.toFixed(1)} 48 32) translate(0 ${shift.toFixed(1)})`}>
        <rect x="20" y="14" width="56" height="36" rx="3" className="attitude-glyph-board" />
        <line x1="48" y1="32" x2="76" y2="32" className="attitude-glyph-axis attitude-glyph-x" />
        <line x1="48" y1="32" x2="48" y2="54" className="attitude-glyph-axis attitude-glyph-y" />
        <line x1="48" y1="32" x2="33" y2="22" className="attitude-glyph-axis attitude-glyph-z" />
        <circle cx="48" cy="32" r="2.5" className="attitude-glyph-origin" />
      </g>
    </svg>
  );
}

/** Compact six-axis readout with a flat attitude glyph for lightweight card summaries. */
export function DeviceMotionSummary({
  state,
  detailed = false,
  compact = false,
  onOpen,
}: {
  state: DeviceState;
  detailed?: boolean;
  compact?: boolean;
  onOpen?: () => void;
}) {
  const { t } = useTranslation();
  if ((state.backed & BACKED.motion) === 0) {
    return null;
  }
  const motion = state.motion;
  const tilt = [0, 1, 2].map((index) => (motion.tilt[index] ?? 0) / 10);
  const accel = [0, 1, 2].map((index) => motion.accel[index] ?? 0);
  const gyro = [0, 1, 2].map((index) => motion.gyro[index] ?? 0);

  if (compact) {
    const scene = (
      <>
        <AttitudeScene tilt={motion.tilt} label={t('state.attitude')} compact />
        <span
          className="motion-model-status"
          data-valid={motion.valid ? 'true' : 'false'}
          title={motion.valid ? t('state.live') : t('state.stale')}
        />
        <span className="sr-only">{motion.valid ? t('state.live') : t('state.stale')}</span>
      </>
    );
    return (
      <section
        className="motion-summary card-motion-model"
        data-detailed={detailed ? 'true' : 'false'}
        data-valid={motion.valid ? 'true' : 'false'}
      >
        {onOpen ? (
          <button
            type="button"
            className="card-motion-open"
            aria-label={t('device.openAttitude')}
            title={t('device.openAttitude')}
            onClick={onOpen}
          >
            {scene}
          </button>
        ) : (
          scene
        )}
      </section>
    );
  }

  return (
    <section className="motion-summary" data-detailed={detailed ? 'true' : 'false'}>
      <Group justify="space-between" gap="xs" wrap="nowrap" mb={4}>
        <Text className="summary-title">{t('state.motion')}</Text>
        <Badge size="xs" variant="light" color={motion.valid ? 'teal' : 'yellow'}>
          {motion.valid ? t('state.live') : t('state.stale')}
        </Badge>
      </Group>
      <div className="motion-body">
        <AttitudeGlyph tilt={motion.tilt} label={t('state.attitude')} />
        <div className="motion-readings">
          <div className="motion-tilt">
            {[t('state.roll'), t('state.pitch'), t('state.yawRel')].map((label, index) => (
              <div key={label} className="motion-reading">
                <span className="motion-label">{label}</span>
                <span className="mono">{(tilt[index] ?? 0).toFixed(1)}°</span>
              </div>
            ))}
          </div>
          <div className="motion-vectors mono">
            <span>
              {t('state.accel')} {accel.map((value) => value.toFixed(0)).join(' / ')}
            </span>
            <span>
              {t('state.gyro')} {gyro.map((value) => value.toFixed(1)).join(' / ')}
            </span>
          </div>
        </div>
      </div>
    </section>
  );
}
