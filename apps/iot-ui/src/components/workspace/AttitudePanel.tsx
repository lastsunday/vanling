import { useState } from 'react';
import { Button, Collapse, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { Attitude } from '../Attitude';
import { ChevronDownIcon, ChevronUpIcon } from '../Icons';
import { BACKED, type DeviceState } from '../../schemas';
import type { SectionId } from '../../sections';

export interface AttitudeSectionProps {
  state: DeviceState;
}

/** Live 3D attitude with collapsible raw readings; history curves live in the monitor tab. */
export function AttitudeSection({ state }: AttitudeSectionProps) {
  const { t } = useTranslation();
  const motion = (state.backed & BACKED.motion) !== 0;
  const [advancedOpen, setAdvancedOpen] = useState(false);

  return (
    <section className="panel attitude-panel">
      {motion ? (
        <Attitude tilt={state.motion.tilt} valid={state.motion.valid} />
      ) : (
        <>
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
            {t('state.motion')}
          </Text>
          <Text size="sm" c="dimmed">
            {t('state.absent')}
          </Text>
        </>
      )}
      <div className="attitude-more">
        <Button
          size="compact-xs"
          variant={advancedOpen ? 'light' : 'subtle'}
          color="gray"
          leftSection={advancedOpen ? <ChevronUpIcon size={14} /> : <ChevronDownIcon size={14} />}
          aria-expanded={advancedOpen}
          onClick={() => setAdvancedOpen((open) => !open)}
        >
          {t('state.advancedData')}
        </Button>
        <Collapse expanded={advancedOpen} className="attitude-advanced">
          {motion ? (
            <Stack gap="xs" mt="sm">
              <Axis label={t('state.accel')} values={state.motion.accel} />
              <Axis label={t('state.gyro')} values={state.motion.gyro} />
              <Axis
                label={t('state.tilt')}
                values={state.motion.tilt.map((value) => value / 10)}
              />
              <Axis
                label={t('state.input')}
                values={[state.input.x, state.input.y]}
                text={state.input.down ? undefined : t('state.up')}
              />
              <Text size="xs" c="dimmed">
                {t('state.motionHint')}
              </Text>
            </Stack>
          ) : (
            <Text size="sm" c="dimmed" mt="sm">
              {t('state.absent')}
            </Text>
          )}
        </Collapse>
      </div>
    </section>
  );
}

export function AttitudeSectionContent({
  section,
  ...props
}: AttitudeSectionProps & { section: SectionId }) {
  switch (section) {
    case 'attitude':
      return <AttitudeSection {...props} />;
    default:
      return null;
  }
}

/** Live attitude panel with 3D board, readings and collapsible raw data. */
export default function AttitudePanel({ state }: AttitudeSectionProps) {
  return <AttitudeSection state={state} />;
}

function Axis({
  label,
  values,
  text,
}: {
  label: string;
  values: number[];
  text?: string;
}) {
  return (
    <div className="attitude-axis">
      <Text size="xs" c="dimmed">
        {label}
      </Text>
      <Text className="mono attitude-axis-value" size="sm">
        {text ?? values.map((value) => value.toFixed(1)).join('   ')}
      </Text>
    </div>
  );
}
