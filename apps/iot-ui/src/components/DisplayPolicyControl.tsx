import { Switch, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { View } from '../manifest';
import { CommandFeedback } from './CommandFeedback';
import {
  DISPLAY_POLICIES,
  ROLE_SCREEN,
  type Action,
  type DeviceState,
  type DisplayPolicyName,
} from '../schemas';

export interface DisplayPolicyContext {
  state?: DeviceState | null;
  send?: ActionSender;
  online?: boolean;
  views?: readonly View[];
  feedbackScope?: string;
}

export function displayPolicyVisible(
  state: DeviceState | null | undefined,
  views?: readonly View[],
): state is DeviceState {
  return Boolean(
    state &&
      state.display &&
      state.roles.includes(ROLE_SCREEN) &&
      (!views || views.includes('display')),
  );
}

export function displayPolicyAction(remoteOnly: boolean): Action {
  const policy: DisplayPolicyName = remoteOnly ? 'remoteOnly' : 'sync';
  return { op: 'display', action: 'policy', policy };
}

function displayPolicyName(state: DeviceState): DisplayPolicyName {
  return DISPLAY_POLICIES[state.display?.policy ?? 0] ?? 'sync';
}

/** Device-level local-screen switch shared by the display panel and remote views. */
export function DisplayPolicySwitch({
  state,
  send,
  online = true,
  views,
  compact = false,
}: DisplayPolicyContext & { compact?: boolean }) {
  const { t } = useTranslation();
  if (!state || !send || !displayPolicyVisible(state, views) || !state.display) {
    return null;
  }
  const disabled = !online || !state.display.panelPresent;
  return (
    <span
      className="display-policy-switch"
      title={state.display.panelPresent ? t('display.policyHint') : t('display.panelAbsent')}
    >
      <Switch
        size="xs"
        checked={displayPolicyName(state) === 'remoteOnly'}
        disabled={disabled}
        label={t(compact ? 'display.policyShort' : 'display.policySwitch')}
        onChange={(event) => {
          if (!disabled) {
            void send(displayPolicyAction(event.currentTarget.checked));
          }
        }}
      />
    </span>
  );
}

/** Compact contextual switch row for mirror and scene views. */
export function RemoteDisplayPolicy({
  state,
  send,
  online = true,
  views,
  feedbackScope,
}: DisplayPolicyContext) {
  const { t } = useTranslation();
  if (!state || !send || !displayPolicyVisible(state, views)) {
    return null;
  }
  return (
    <div className="remote-display-policy">
      <DisplayPolicySwitch state={state} send={send} online={online} views={views} compact />
      {feedbackScope ? <CommandFeedback scope={feedbackScope} /> : null}
      <Text size="xs" c="dimmed" className="remote-display-policy-hint">
        {t(state.display?.panelPresent ? 'display.policyHint' : 'display.policyDetachedHint')}
      </Text>
    </div>
  );
}
