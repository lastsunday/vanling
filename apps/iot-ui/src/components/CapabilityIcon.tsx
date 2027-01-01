import type { CapabilityId } from '../capabilities';
import {
  CameraIcon,
  ClockIcon,
  FolderIcon,
  LampIcon,
  MicIcon,
  MotionIcon,
  MusicIcon,
  RecordIcon,
  ServerIcon,
  SignalIcon,
  SunIcon,
  ThermometerIcon,
} from './Icons';

/** One glyph per device role or backed capability. */
export function CapabilityIcon({ id, size = 15 }: { id: CapabilityId; size?: number }) {
  switch (id) {
    case 'screen':
      return <SunIcon size={size} />;
    case 'lamp':
      return <LampIcon size={size} />;
    case 'motion':
      return <MotionIcon size={size} />;
    case 'audio':
      return <MicIcon size={size} />;
    case 'playback':
      return <MusicIcon size={size} />;
    case 'camera':
      return <CameraIcon size={size} />;
    case 'network':
      return <SignalIcon size={size} />;
    case 'recording':
      return <RecordIcon size={size} />;
    case 'files':
      return <FolderIcon size={size} />;
    case 'server':
      return <ServerIcon size={size} />;
    case 'environment':
      return <ThermometerIcon size={size} />;
    case 'clock':
      return <ClockIcon size={size} />;
  }
}
