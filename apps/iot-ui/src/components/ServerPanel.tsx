import { Badge, Button, Group, Stack, Switch, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { DeviceEntry } from '../devices';
import { isSameOrigin } from '../endpoint';
import { useNow } from '../hooks';
import { ROLE_SCREEN, type DeviceState, type ServerState } from '../schemas';
import {
  certDownloadUrl,
  effectiveServerUrl,
  SERVER_PAUSE_SECONDS,
  serverPauseCountdown,
  serverPorts,
  serverServeAction,
  serverWebConfigAction,
  toggleServerListener,
  type ServerStopMode,
  type ServerWebConfig,
} from '../serverInfo';
import { CopyValueButton } from './CopyValueButton';
import { LockIcon, ServerIcon } from './Icons';

const wsEndpoints = [
  ['WS', '/ws'],
  ['WS', '/ws/video'],
] as const;

const httpEndpoints = [
  ['GET', '/api/v1/hello'],
  ['GET', '/api/v1/manifest'],
  ['POST', '/api/v1/session'],
  ['GET', '/api/v1/cert'],
] as const;

function ServerStatus({
  server,
  countdown,
}: {
  server: ServerState;
  countdown: number;
}) {
  const { t } = useTranslation();
  if (server.serving) {
    return (
      <Badge size="xs" variant="light" color="teal">
        {t('device.serverServing')}
      </Badge>
    );
  }
  if (countdown > 0) {
    return (
      <Badge size="xs" variant="light" color="yellow">
        {t('device.serverPaused', { count: countdown })}
      </Badge>
    );
  }
  return (
    <Badge size="xs" variant="light" color="gray">
      {t('device.serverStopped')}
    </Badge>
  );
}

function ApiEndpoints({ baseAddress }: { baseAddress: string | null }) {
  const { t } = useTranslation();
  return (
    <div className="server-panel-api">
      <Text size="xs" c="dimmed" tt="uppercase" className="server-panel-label">
        {t('system.api')}
      </Text>
      <Text size="xs" c="dimmed" mb="xs">
        {t('system.endpoints')}
      </Text>
      {baseAddress ? (
        <div className="endpoint-base">
          <span className="endpoint-group-title">{t('system.baseAddress')}</span>
          <span className="mono endpoint-base-value" title={baseAddress}>
            {baseAddress}
          </span>
          <CopyValueButton
            value={baseAddress}
            copyLabel={t('common.copy')}
            copiedLabel={t('common.copied')}
            failedLabel={t('common.copyFailed')}
          />
        </div>
      ) : null}
      <div className="endpoint-list">
        <Text className="endpoint-group-title">{t('system.apiWs')}</Text>
        {wsEndpoints.map(([method, path]) => (
          <div key={path} className="endpoint-row is-ws">
            <Badge size="xs" variant="light" className="mono endpoint-method is-ws">
              {method}
            </Badge>
            <Text size="xs" className="mono endpoint-path" title={path}>
              {path}
            </Text>
            <CopyValueButton
              value={path}
              copyLabel={t('system.copyPath')}
              copiedLabel={t('common.copied')}
              failedLabel={t('common.copyFailed')}
            />
          </div>
        ))}
        <Text className="endpoint-group-title">{t('system.apiHttp')}</Text>
        {httpEndpoints.map(([method, path]) => {
          const tone = method.toLowerCase();
          return (
            <div key={path} className={`endpoint-row is-${tone}`}>
              <Badge
                size="xs"
                variant="light"
                className={`mono endpoint-method is-${tone}`}
              >
                {method}
              </Badge>
              <Text size="xs" className="mono endpoint-path" title={path}>
                {path}
              </Text>
              <CopyValueButton
                value={path}
                copyLabel={t('system.copyPath')}
                copiedLabel={t('common.copied')}
                failedLabel={t('common.copyFailed')}
              />
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function ServerPanel({
  entry,
  state,
  send,
  online,
  pauseUntil,
  sameOrigin,
  canControl = true,
  canConfig = true,
  onRequestStop,
}: {
  entry: DeviceEntry;
  state: DeviceState;
  send: ActionSender;
  online: boolean;
  pauseUntil?: number | null;
  sameOrigin?: boolean;
  canControl?: boolean;
  canConfig?: boolean;
  onRequestStop: (mode: ServerStopMode) => void;
}) {
  const { t } = useTranslation();
  const now = useNow();
  const server = state.server;
  if (!server) {
    return null;
  }
  const baseAddress = entry.addresses[0] ?? state.link.address ?? null;
  const address = entry.addresses[0] ?? (state.link.address ? `http://${state.link.address}` : null);
  const endpoint = effectiveServerUrl(address, server);
  const certHref = certDownloadUrl(address, server);
  const security = server.https ? t('device.serverTls') : t('device.serverHttp');
  const countdown = serverPauseCountdown(server, pauseUntil, now);
  const countdownPercent = Math.min(
    100,
    Math.max(0, Math.round((countdown / SERVER_PAUSE_SECONDS) * 100)),
  );
  const selfHosted =
    sameOrigin ??
    entry.addresses.some((item) => {
      return isSameOrigin(item);
    });
  const holdAvailable = server.serving && state.roles.includes(ROLE_SCREEN);
  const disabled = !online || !canControl;
  const configDisabled = !online || !canConfig;
  const httpDisabled = configDisabled || (server.http && !server.https);
  const httpsDisabled =
    configDisabled || !server.tls || (server.https && !server.http);
  const redirectDisabled =
    configDisabled || !server.tls || !server.http || !server.https;

  const updateListeners = (next: ServerWebConfig | null) => {
    if (!next) {
      return;
    }
    void send(serverWebConfigAction(next));
  };

  return (
    <Stack gap="sm" className="server-panel">
      <div className="server-panel-head">
        <span className="server-panel-mark" aria-hidden>
          <ServerIcon size={18} />
          {server.https ? <LockIcon size={11} /> : null}
        </span>
        <Stack gap={2} className="server-panel-title">
          <Text size="sm" fw={600}>
            {t('device.server')}
          </Text>
          <Text size="xs" c="dimmed">
            {t('device.serverPanelHint')}
          </Text>
        </Stack>
        <ServerStatus server={server} countdown={countdown} />
      </div>

      <div className="server-panel-facts">
        <div className="server-panel-fact">
          <span className="server-panel-label">{t('device.serverPort')}</span>
          <span className="mono">{serverPorts(server)}</span>
        </div>
        <div className="server-panel-fact">
          <span className="server-panel-label">{t('device.security')}</span>
          <span className={`server-panel-security${server.https ? ' is-tls' : ''}`}>
            {security}
          </span>
        </div>
      </div>

      {!server.serving && countdown > 0 ? (
        <div
          className="server-panel-countdown"
          role="timer"
          aria-label={t('device.serverCountdownLabel', { count: countdown })}
        >
          <div className="server-panel-countdown-head">
            <Text size="xs" className="server-panel-label">
              {t('device.serverCountdownTitle')}
            </Text>
            <span className="server-panel-countdown-value mono" aria-hidden>
              {countdown}
              <span className="server-panel-countdown-unit">
                {t('device.serverCountdownUnit')}
              </span>
            </span>
          </div>
          <div className="server-panel-progress" aria-hidden>
            <span style={{ width: `${countdownPercent}%` }} />
          </div>
          <Text size="xs" c="dimmed">
            {t('device.serverAutoResumeHint', { count: countdown })}
          </Text>
        </div>
      ) : null}

      {!server.serving && server.resumeIn === 0 ? (
        <Text size="xs" c="dimmed">
          {t('device.serverHoldHint')}
        </Text>
      ) : null}

      {endpoint ? (
        <div className="server-panel-endpoint">
          <Text size="xs" className="server-panel-label">
            {t('device.primaryEndpoint')}
          </Text>
          <Group gap={4} wrap="nowrap" className="server-panel-link-row">
            <a
              className="server-panel-link mono"
              href={endpoint}
              target="_blank"
              rel="noreferrer"
              title={t('device.serverOpen')}
            >
              {endpoint}
            </a>
            <CopyValueButton
              value={endpoint}
              copyLabel={t('device.serverCopyAddress')}
              copiedLabel={t('common.copied')}
              failedLabel={t('common.copyFailed')}
            />
          </Group>
        </div>
      ) : null}

      {certHref ? (
        <a className="server-panel-cert" href={certHref} download="vanling-ca.der">
          {t('device.serverCert')}
        </a>
      ) : null}

      <div className="server-panel-config">
        <Text size="xs" className="server-panel-label">
          {t('device.serverListeners')}
        </Text>
        <div className="server-panel-switches">
          <span
            title={
              httpDisabled && online && canConfig && server.http && !server.https
                ? t('device.serverHttpLastListener')
                : undefined
            }
          >
            <Switch
              size="xs"
              checked={server.http}
              disabled={httpDisabled}
              label={t('device.serverHttp')}
              onChange={() => updateListeners(toggleServerListener(server, 'http'))}
            />
          </span>
          <span
            title={
              httpsDisabled && online && canConfig
                ? t(!server.tls ? 'device.serverHttpsNoTls' : 'device.serverHttpLastListener')
                : undefined
            }
          >
            <Switch
              size="xs"
              checked={server.https}
              disabled={httpsDisabled}
              label={t('device.serverHttps')}
              onChange={() => updateListeners(toggleServerListener(server, 'https'))}
            />
          </span>
          <span
            title={
              redirectDisabled && online && canConfig && server.tls
                ? t('device.serverRedirectNeedsBoth')
                : undefined
            }
          >
            <Switch
              size="xs"
              checked={server.redirect}
              disabled={redirectDisabled}
              label={t('device.serverRedirect')}
              onChange={() => updateListeners(toggleServerListener(server, 'redirect'))}
            />
          </span>
        </div>
      </div>

      <Group gap="xs" className="server-panel-actions">
        {server.serving ? (
          <>
            <Button
              size="xs"
              variant="light"
              color="yellow"
              disabled={disabled}
              onClick={() => onRequestStop('pause')}
            >
              {t('device.serverPause')}
            </Button>
            {holdAvailable ? (
              <Button
                size="xs"
                variant="light"
                color="red"
                disabled={disabled}
                onClick={() => onRequestStop('hold')}
              >
                {t('device.serverHoldStop')}
              </Button>
            ) : null}
          </>
        ) : (
          <Button
            size="xs"
            variant="light"
            color="teal"
            disabled={disabled}
            onClick={() => {
              void send(serverServeAction());
            }}
          >
            {t('device.serverResumeNow')}
          </Button>
        )}
      </Group>

      {selfHosted && server.serving ? (
        <Text size="xs" c="dimmed">
          {t('device.serverSelfHostedHint')}
        </Text>
      ) : null}

      {!online ? (
        <Text size="xs" c="dimmed">
          {t('device.serverControlOfflineHint')}
        </Text>
      ) : !canControl || !canConfig ? (
        <Text size="xs" c="dimmed">
          {t('device.serverControlFirmwareHint')}
        </Text>
      ) : null}

      {online && canConfig && !server.tls ? (
        <Text size="xs" c="dimmed">
          {t('device.serverHttpsNoTls')}
        </Text>
      ) : null}

      <ApiEndpoints baseAddress={baseAddress} />
    </Stack>
  );
}
