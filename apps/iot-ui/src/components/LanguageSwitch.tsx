import { SegmentedControl } from '@mantine/core';
import { useTranslation } from 'react-i18next';

const languages = [
  { label: '中文', value: 'zh' },
  { label: 'English', value: 'en' },
];

export function LanguageSwitch({ size = 'xs' }: { size?: 'xs' | 'sm' }) {
  const { i18n } = useTranslation();
  return (
    <SegmentedControl
      size={size}
      value={i18n.language.startsWith('zh') ? 'zh' : 'en'}
      onChange={(lang) => void i18n.changeLanguage(lang)}
      data={languages}
    />
  );
}
