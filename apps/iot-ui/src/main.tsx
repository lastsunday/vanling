import './storage';
import './i18n';
import './mantine.css';
import './styles.css';
import { StrictMode } from 'react';
import ReactDOM from 'react-dom/client';
import { MantineProvider, type CSSVariablesResolver } from '@mantine/core';
import { App } from './App';

const mono = "ui-monospace, 'SFMono-Regular', 'JetBrains Mono', Menlo, Consolas, monospace";

/** Mantine roles point at the console tokens so every palette moves the component kit with it. */
const resolver: CSSVariablesResolver = () => {
  const scheme = {
    '--mantine-color-body': 'var(--deck-bg)',
    '--mantine-color-text': 'var(--deck-ink)',
    '--mantine-color-dimmed': 'var(--deck-dim)',
    '--mantine-color-bright': 'var(--deck-ink)',
    '--mantine-color-placeholder': 'var(--deck-muted)',
    '--mantine-color-error': 'var(--deck-alarm)',
    '--mantine-color-anchor': 'var(--deck-accent)',
    '--mantine-color-default': 'var(--deck-panel)',
    '--mantine-color-default-hover': 'var(--deck-nav-active)',
    '--mantine-color-default-color': 'var(--deck-ink)',
    '--mantine-color-default-border': 'var(--deck-line-strong)',
    '--mantine-color-disabled': 'var(--deck-panel)',
    '--mantine-color-disabled-color': 'var(--deck-muted)',
    '--mantine-color-disabled-border': 'var(--deck-line)',
    '--mantine-primary-color-contrast': 'var(--deck-on-accent)',
    '--mantine-color-teal-filled': 'var(--deck-accent-fill)',
    '--mantine-color-teal-filled-hover': 'var(--deck-accent-fill-hover)',
    '--mantine-color-teal-light': 'var(--deck-accent-soft)',
    '--mantine-color-teal-light-hover': 'var(--deck-accent-soft-hover)',
    '--mantine-color-teal-light-color': 'var(--deck-accent)',
    '--mantine-color-teal-text': 'var(--deck-accent)',
    '--mantine-color-teal-contrast': 'var(--deck-on-accent)',
    '--mantine-color-blue-filled': 'var(--deck-accent-fill)',
    '--mantine-color-blue-filled-hover': 'var(--deck-accent-fill-hover)',
    '--mantine-color-blue-light': 'var(--deck-accent-soft)',
    '--mantine-color-blue-light-hover': 'var(--deck-accent-soft-hover)',
    '--mantine-color-blue-light-color': 'var(--deck-accent)',
    '--mantine-color-blue-text': 'var(--deck-accent)',
    '--mantine-color-blue-contrast': 'var(--deck-on-accent)',
    '--mantine-color-red-filled': 'var(--deck-alarm-fill)',
    '--mantine-color-red-filled-hover': 'var(--deck-alarm-fill-hover)',
    '--mantine-color-red-light': 'var(--deck-alarm-soft)',
    '--mantine-color-red-light-hover': 'var(--deck-alarm-soft-hover)',
    '--mantine-color-red-light-color': 'var(--deck-alarm)',
    '--mantine-color-red-text': 'var(--deck-alarm)',
    '--mantine-color-red-contrast': '#ffffff',
    '--mantine-color-yellow-filled': 'var(--deck-warn-fill)',
    '--mantine-color-yellow-filled-hover': 'var(--deck-warn-fill-hover)',
    '--mantine-color-yellow-light': 'var(--deck-warn-soft)',
    '--mantine-color-yellow-light-hover': 'var(--deck-warn-soft-hover)',
    '--mantine-color-yellow-light-color': 'var(--deck-warn)',
    '--mantine-color-yellow-text': 'var(--deck-warn)',
    '--mantine-color-yellow-contrast': '#ffffff',
    '--mantine-color-gray-filled': 'var(--deck-line-strong)',
    '--mantine-color-gray-filled-hover': 'var(--deck-line-strong)',
    '--mantine-color-gray-light': 'var(--deck-ink-soft)',
    '--mantine-color-gray-light-hover': 'var(--deck-nav-active)',
    '--mantine-color-gray-light-color': 'var(--deck-dim)',
    '--mantine-color-gray-text': 'var(--deck-dim)',
  };
  return {
    variables: {
      '--mantine-primary-color-filled': 'var(--deck-accent-fill)',
      '--mantine-primary-color-filled-hover': 'var(--deck-accent-fill-hover)',
      '--mantine-primary-color-light': 'var(--deck-accent-soft)',
      '--mantine-primary-color-light-hover': 'var(--deck-accent-soft-hover)',
      '--mantine-primary-color-light-color': 'var(--deck-accent)',
    },
    light: scheme,
    dark: scheme,
  };
};

const root = ReactDOM.createRoot(document.getElementById('root')!);

root.render(
  <StrictMode>
    <MantineProvider
      defaultColorScheme="dark"
      cssVariablesResolver={resolver}
      theme={{
        primaryColor: 'teal',
        fontFamilyMonospace: mono,
        fontSizes: { xs: '11px', sm: '13px', md: '14px', lg: '16px', xl: '20px' },
        radius: { xs: '4px', sm: '6px', md: '8px', lg: '10px', xl: '12px' },
        defaultRadius: 'md',
      }}
    >
      <App />
    </MantineProvider>
  </StrictMode>,
);

export { root };
