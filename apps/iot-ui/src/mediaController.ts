import { useSyncExternalStore } from 'react';
import {
  DEFAULT_AUDIO_CONFIG,
  DEFAULT_CAMERA_SETTINGS,
  DEFAULT_REMOTE_SETTINGS,
  DEFAULT_RESOURCE_TIER,
  MediaSession,
  paintDeviceFrame,
  recordingOgg,
  recordingWav,
  videoGeometry,
  type AudioConfig,
  type FileAnalysis,
  type FileStatus,
  type RecordingChunk,
  type ResourceTier,
  type VideoSettings,
} from './media';
import type { DeviceSession } from './session';
import {
  anyLampActive,
  backlightAction,
  lampOffActions,
  lightActions,
  screenBacklightActive,
  screenGlowActive,
  screenGlowOffAction,
} from './deviceActions';
import type { DeviceState, Recording } from './schemas';
import { flashFeedback } from './feedback';
import { encodeVlrRecording } from './files';
import {
  preferredServerStopMode,
  serverStopAction,
  type ServerStopMode,
} from './serverInfo';
import {
  compareTracks,
  isAudioFile,
  pickedPath,
  trackPath,
  type PickedSelection,
} from './playlistFiles';
import {
  PlaylistConflictError,
  defaultPlaylistPersistence,
  type LoadedPlaylist,
  type PlaylistAddInput,
  type PlaylistMetaInput,
  type PlaylistPersistence,
  type TrackAvailability,
} from './playlistStore';

/** State fields the device-level media tasks keep subscribed on their own owner. */
export const MEDIA_FIELDS = [
  'backed',
  'roles',
  'lights',
  'backlight',
  'glow',
  'page',
  'audio',
  'level',
  'playback',
  'muted',
  'volume',
  'recordings',
  'server',
] as const;

export type MediaTask =
  | 'listen'
  | 'talk'
  | 'recording'
  | 'deviceVideo'
  | 'remote'
  | 'file'
  | 'playback'
  | 'deviceRecording'
  | 'deviceRecordingPlayback'
  | 'localRecordingPlayback'
  | 'lamp'
  | 'glow'
  | 'backlight'
  | 'server';

const MEDIA_TASK_IDS: ReadonlySet<MediaTask> = new Set([
  'listen',
  'talk',
  'recording',
  'deviceVideo',
  'remote',
  'file',
  'playback',
  'deviceRecording',
  'deviceRecordingPlayback',
  'localRecordingPlayback',
]);

/** Active tasks for one device; shared by task indicators, cards and the device list. */
export function activeMediaTasks(
  snapshot: MediaSnapshot,
  state: DeviceState | null,
): MediaTask[] {
  const tasks: MediaTask[] = [];
  if (snapshot.listening) {
    tasks.push('listen');
  }
  if (snapshot.talking) {
    tasks.push('talk');
  }
  if (state?.audio === 1 && !snapshot.listening) {
    tasks.push('recording');
  }
  if (snapshot.deviceVideo) {
    tasks.push('deviceVideo');
  }
  if (snapshot.remote) {
    tasks.push('remote');
  }
  if (snapshot.filePlaying || snapshot.filePreparing) {
    tasks.push('file');
  }
  if (state?.playback === 1) {
    tasks.push('playback');
  }
  if (snapshot.deviceRecording) {
    tasks.push('deviceRecording');
  }
  if (snapshot.recordingPlayback !== null) {
    tasks.push('deviceRecordingPlayback');
  }
  if (snapshot.localRecordingPlayback !== null) {
    tasks.push('localRecordingPlayback');
  }
  if (state) {
    if (anyLampActive(state)) {
      tasks.push('lamp');
    }
    if (screenGlowActive(state)) {
      tasks.push('glow');
    }
    if (screenBacklightActive(state)) {
      tasks.push('backlight');
    }
    if (state.server?.serving) {
      tasks.push('server');
    }
  }
  return tasks;
}

/** Media-only subset of {@link activeMediaTasks}, excluding ambient lighting tasks. */
export function mediaActiveTasks(
  snapshot: MediaSnapshot,
  state: DeviceState | null,
): MediaTask[] {
  return activeMediaTasks(snapshot, state).filter((task) => MEDIA_TASK_IDS.has(task));
}

export interface RecordingDownload {
  id: number;
  received: number;
  total: number;
}

export type RecordingFormat = 'wav' | 'opus' | 'vlr';

export interface DownloadedRecording {
  id: number;
  bytes: Uint8Array;
  total: number;
  format: RecordingFormat;
}

/** One queued file: the browser keeps the handle, so a folder costs no reads until play. */
export interface PlaylistTrack {
  id: number;
  name: string;
  path: string;
}

export type PlayMode = 'order' | 'repeat-all' | 'repeat-one' | 'shuffle';

export interface AddFilesResult {
  added: number;
  ignored: number;
}

type PlaylistError = 'storage' | 'conflict';

type QueuedTrack = PlaylistTrack & {
  file: File | null;
  availability: TrackAvailability;
};

interface AppendEntry {
  file: File;
  name: string;
  path: string;
  handle?: FileSystemFileHandle;
  root?: { handle: FileSystemDirectoryHandle; relativePath: string };
}

export interface MediaControllerOptions {
  persistence?: PlaylistPersistence;
}

export interface MediaSnapshot {
  revision: number;
  connected: boolean;
  listening: boolean;
  talking: boolean;
  deviceVideo: boolean;
  remote: boolean;
  videoTier: ResourceTier;
  remoteTier: ResourceTier;
  cameraSettings: VideoSettings;
  remoteSettings: VideoSettings;
  audioConfig: AudioConfig;
  playVolume: number;
  cameraRecording: boolean;
  cameraClip: { url: string; name: string } | null;
  file: File | null;
  fileName: string | null;
  fileEnvelope: readonly number[];
  filePlaying: boolean;
  filePreparing: boolean;
  filePosition: number;
  fileElapsed: number;
  fileTotal: number;
  fileLevel: number;
  playlist: readonly PlaylistTrack[];
  playlistReady: boolean;
  playlistAvailability: Readonly<Record<number, TrackAvailability>>;
  playlistError: PlaylistError | null;
  currentTrackId: number | null;
  selectedTrackId: number | null;
  playMode: PlayMode;
  recordings: readonly Recording[];
  deviceRecording: boolean;
  recordingPlayback: number | null;
  localRecordingPlayback: number | null;
  recordingDownload: RecordingDownload | null;
  downloadedRecording: DownloadedRecording | null;
  error: string | null;
}

const FILE_HALTED = {
  filePlaying: false,
  filePreparing: false,
  filePosition: 0,
  fileElapsed: 0,
  fileLevel: 0,
} as const satisfies Partial<MediaSnapshot>;

const FILE_CLEARED = {
  ...FILE_HALTED,
  fileEnvelope: [],
  fileTotal: 0,
} as const satisfies Partial<MediaSnapshot>;

const INITIAL: MediaSnapshot = {
  revision: 0,
  connected: false,
  listening: false,
  talking: false,
  deviceVideo: false,
  remote: false,
  videoTier: DEFAULT_RESOURCE_TIER,
  remoteTier: DEFAULT_RESOURCE_TIER,
  cameraSettings: { ...DEFAULT_CAMERA_SETTINGS },
  remoteSettings: { ...DEFAULT_REMOTE_SETTINGS },
  audioConfig: DEFAULT_AUDIO_CONFIG,
  playVolume: 80,
  cameraRecording: false,
  cameraClip: null,
  file: null,
  fileName: null,
  fileEnvelope: [],
  filePlaying: false,
  filePreparing: false,
  filePosition: 0,
  fileElapsed: 0,
  fileTotal: 0,
  fileLevel: 0,
  playlist: [],
  playlistReady: true,
  playlistAvailability: {},
  playlistError: null,
  currentTrackId: null,
  selectedTrackId: null,
  playMode: 'order',
  recordings: [],
  deviceRecording: false,
  recordingPlayback: null,
  localRecordingPlayback: null,
  recordingDownload: null,
  downloadedRecording: null,
  error: null,
};

const controllers = new Map<string, MediaController>();
let controllerList: readonly MediaController[] = [];
const globalListeners = new Set<() => void>();

function publishControllers(): void {
  controllerList = [...controllers.values()];
  for (const listener of globalListeners) {
    listener();
  }
}

function subscribeControllers(listener: () => void): () => void {
  globalListeners.add(listener);
  return () => {
    globalListeners.delete(listener);
  };
}

function getControllers(): readonly MediaController[] {
  return controllerList;
}

export function mediaControllers(): readonly MediaController[] {
  return controllerList;
}

/** Returns this device's resident media controller, creating it on first use. */
export function mediaControllerFor(
  session: DeviceSession,
  options?: MediaControllerOptions,
): MediaController {
  const deviceId = session.getEntry().id;
  let controller = controllers.get(deviceId);
  if (!controller) {
    controller = new MediaController(session, options);
    controllers.set(deviceId, controller);
    publishControllers();
  }
  return controller;
}

/** Clears the persisted playlist for a removed device without touching other open tabs' tasks. */
export function forgetMediaPlaylist(deviceId: string): void {
  const controller = controllers.get(deviceId);
  if (controller) {
    controller.forgetPlaylist();
    return;
  }
  const persistence = defaultPlaylistPersistence();
  if (!persistence.available) {
    return;
  }
  void persistence.clear(deviceId, null).catch(() => undefined);
}

/** Stops every task, releases captures and removes the controller for a removed device. */
export function disposeMediaController(deviceId: string): void {
  const controller = controllers.get(deviceId);
  if (!controller) {
    return;
  }
  controllers.delete(deviceId);
  controller.dispose();
  publishControllers();
}

export function disposeMediaControllers(): void {
  const list = [...controllers.values()];
  controllers.clear();
  for (const controller of list) {
    controller.dispose();
  }
  publishControllers();
}

/** One device's resident media tasks; the page only binds its canvas and preview. */
export class MediaController {
  private readonly session: DeviceSession;
  private readonly media: MediaSession;
  private readonly persistence: PlaylistPersistence;
  private readonly listeners = new Set<() => void>();
  private readonly unsubscribeSession: () => void;
  private readonly unsubscribeBinary: () => void;
  private readonly unsubscribeVideo: () => void;
  private state: MediaSnapshot = INITIAL;
  private connected = false;
  private audioSent = false;
  private captureSent = false;
  private videoOpen = false;
  private previewStream: MediaStream | null = null;
  private canvas: HTMLCanvasElement | null = null;
  private preview: HTMLVideoElement | null = null;
  private fileToken = 0;
  private tracks: QueuedTrack[] = [];
  private nextTrackId = 1;
  private shuffleQueue: number[] = [];
  private shuffleHistory: number[] = [];
  private shuffleFuture: number[] = [];
  private preparing: { id: number; token: number } | null = null;
  private talkToken = 0;
  private talkPending = false;
  private recorder: MediaRecorder | null = null;
  private recorderChunks: Blob[] = [];
  private disposed = false;
  private pendingDownload: {
    id: number;
    purpose: 'download' | 'local';
    format?: RecordingFormat;
    playOnComplete: boolean;
    total: number;
    received: number;
    chunks: Map<number, Uint8Array>;
  } | null = null;
  private recordingBytes = new Map<number, Uint8Array>();
  private localToken = 0;
  private playlistRevision = 0;
  private playlistGeneration = 0;
  private persistQueue: Promise<void> = Promise.resolve();
  private forgotten = false;
  private pendingClear = false;
  private authorizing = new Set<number>();

  constructor(session: DeviceSession, options?: MediaControllerOptions) {
    this.session = session;
    this.persistence =
      options?.persistence ?? defaultPlaylistPersistence();
    this.connected = session.getSnapshot().status === 'open';
    this.state = {
      ...INITIAL,
      connected: this.connected,
      playlistReady: !this.persistence.available,
      recordings: session.getSnapshot().state?.recordings ?? [],
    };
    this.media = new MediaSession({
      sendBinary: (frame) => this.session.sendBinary(frame),
      sendVideo: (frame) => this.session.sendVideo(frame),
      onDeviceFrame: (jpeg, width, height) => {
        paintDeviceFrame(this.canvas, jpeg, width, height);
      },
      get connected() {
        return session.getSnapshot().status === 'open';
      },
      onFileProgress: (status) => this.onFileProgress(status),
      onFileEnvelope: (values) => {
        if (
          this.preparing !== null &&
          this.preparing.token === this.fileToken &&
          this.preparing.id === this.state.currentTrackId
        ) {
          this.patch({ fileEnvelope: values });
        }
      },
      onFileEnded: () => this.onFileEnded(),
      flushSpeaker: () => this.session.flushSpeaker(),
      onError: (message) => this.patch({ error: message }),
      onRecordingChunk: (chunk) => this.onRecordingChunk(chunk),
      onLocalRecordingEnded: () => this.onLocalRecordingEnded(),
    });
    this.media.setAudioConfig(this.state.audioConfig);
    this.media.setPlaybackVolume(this.state.playVolume);
    this.media.setCameraSettings(this.state.remoteSettings);
    // Both sockets carry binary lanes the session multiplexes by lane byte.
    this.unsubscribeBinary = session.onBinary((payload) => {
      this.media.handleBinary(new Uint8Array(payload));
    });
    this.unsubscribeVideo = session.onVideoBinary((payload) => {
      this.media.handleBinary(new Uint8Array(payload));
    });
    session.setFields([...MEDIA_FIELDS], 'media');
    this.unsubscribeSession = session.subscribe(() => this.onSession());
    window.addEventListener('pagehide', this.onPageHide);
    if (this.persistence.available) {
      void this.hydrate();
    }
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): MediaSnapshot => this.state;

  get deviceId(): string {
    return this.session.getEntry().id;
  }

  getSession(): DeviceSession {
    return this.session;
  }

  private patch(partial: Partial<MediaSnapshot>): void {
    if (this.disposed) {
      return;
    }
    this.state = {
      ...this.state,
      ...partial,
      revision: this.state.revision + 1,
    };
    for (const listener of this.listeners) {
      listener();
    }
  }

  private onSession(): void {
    const snapshot = this.session.getSnapshot();
    const connected = snapshot.status === 'open';
    const recordings = snapshot.state?.recordings ?? [];
    if (connected === this.connected) {
      if (!sameRecordings(recordings, this.state.recordings)) {
        this.pruneRecordings(recordings);
        this.patch({ recordings });
      }
      return;
    }
    const was = this.connected;
    this.connected = connected;
    if (!connected && was) {
      this.stopAll(true);
    }
    if (connected) {
      this.pruneRecordings(recordings);
    }
    this.patch({ connected, recordings });
  }

  /** Drops cached audio and playback state for recordings the device no longer lists. */
  private pruneRecordings(recordings: readonly Recording[]): void {
    const live = new Set(recordings.map((item) => item.id));
    for (const id of this.recordingBytes.keys()) {
      if (!live.has(id)) {
        this.recordingBytes.delete(id);
      }
    }
    if (
      this.state.localRecordingPlayback !== null &&
      !live.has(this.state.localRecordingPlayback)
    ) {
      this.stopRecordingLocalPlayback();
    }
    if (
      this.state.recordingPlayback !== null &&
      !live.has(this.state.recordingPlayback)
    ) {
      this.patch({ recordingPlayback: null });
    }
  }

  private onPageHide = (): void => {
    if (!this.disposed) {
      this.stopAll(true);
    }
  };

  bindCanvas(canvas: HTMLCanvasElement | null): void {
    this.canvas = canvas;
  }

  bindPreview(preview: HTMLVideoElement | null): void {
    this.preview = preview;
    if (!preview) {
      return;
    }
    if (this.previewStream) {
      preview.srcObject = this.previewStream;
      void Promise.resolve(preview.play()).catch(() => undefined);
    } else {
      preview.srcObject = null;
    }
  }

  startCameraRecording(): boolean {
    if (typeof MediaRecorder === 'undefined' || !this.previewStream) {
      flashFeedback(this.deviceId, 'media.previewUnavailable', 'error');
      return false;
    }
    if (this.recorder && this.recorder.state !== 'inactive') {
      return false;
    }
    try {
      const recorder = new MediaRecorder(this.previewStream);
      this.recorderChunks = [];
      recorder.ondataavailable = (event) => {
        if (event.data && event.data.size > 0) {
          this.recorderChunks.push(event.data);
        }
      };
      recorder.onstop = () => {
        if (this.recorder === recorder) {
          this.recorder = null;
        }
        if (this.disposed) {
          return;
        }
        const blob = new Blob(this.recorderChunks, {
          type: recorder.mimeType || 'video/webm',
        });
        const url = URL.createObjectURL(blob);
        if (this.state.cameraClip) {
          URL.revokeObjectURL(this.state.cameraClip.url);
        }
        this.patch({
          cameraRecording: false,
          cameraClip: { url, name: `vanling-camera-${Date.now()}.webm` },
        });
        flashFeedback(this.deviceId, 'media.cameraRecordingSaved', 'ok');
      };
      recorder.start();
      this.recorder = recorder;
      this.patch({ cameraRecording: true });
      flashFeedback(this.deviceId, 'media.cameraRecordingStarted', 'info');
      return true;
    } catch {
      flashFeedback(this.deviceId, 'media.previewUnavailable', 'error');
      return false;
    }
  }

  stopCameraRecording(): void {
    const recorder = this.recorder;
    if (recorder && recorder.state !== 'inactive') {
      recorder.stop();
    }
    this.recorder = null;
    if (this.state.cameraRecording) {
      this.patch({ cameraRecording: false });
    }
  }

  downloadCameraClip(): void {
    const clip = this.state.cameraClip;
    if (!clip) {
      return;
    }
    const anchor = document.createElement('a');
    anchor.href = clip.url;
    anchor.download = clip.name;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
  }

  private attachPreview(stream: MediaStream | null): void {
    this.previewStream = stream;
    if (!this.preview) {
      return;
    }
    this.preview.srcObject = stream;
    if (stream) {
      void Promise.resolve(this.preview.play()).catch(() => undefined);
    }
  }

  setError(message: string | null): void {
    this.patch({ error: message });
  }

  private fail(problem: unknown): void {
    this.patch({
      error: problem instanceof Error ? problem.message : String(problem),
    });
  }

  /** Starts local listening and the coupled device capture; closing sends `audio:false`. */
  setListening(next: boolean): void {
    if (next === this.state.listening) {
      return;
    }
    this.setError(null);
    if (!next) {
      this.media.stopPlayback();
      this.audioSent = false;
      this.patch({ listening: false });
      this.session.sendMedia({ audio: false });
      return;
    }
    if (
      this.state.recordingPlayback !== null &&
      !this.stopRecordingPlayback()
    ) {
      return;
    }
    try {
      this.media.startPlayback();
    } catch (problem) {
      this.fail(problem);
      return;
    }
    this.audioSent = true;
    this.patch({ listening: true });
    this.session.sendMedia({ audio: true });
  }

  /** Device-side capture intent; `media.audio:false` also stops it on the firmware. */
  setCapture(next: boolean): void {
    this.setError(null);
    this.captureSent = next;
    void this.session.sendAction({
      op: 'audio',
      action: next ? 'start' : 'stop',
    });
  }

  /** Explicit capture stop releases the microphone lane and clears device recording. */
  stopCapture(): void {
    this.setError(null);
    this.captureSent = false;
    if (this.state.listening) {
      this.setListening(false);
    } else {
      this.session.sendMedia({ audio: false });
    }
    void this.session.sendAction({ op: 'audio', action: 'stop' });
  }

  async setTalking(next: boolean): Promise<void> {
    if (next === this.state.talking) {
      if (next || !this.talkPending) {
        return;
      }
    }
    if (next && this.talkPending) {
      return;
    }
    this.setError(null);
    if (!next) {
      this.talkToken += 1;
      this.talkPending = false;
      this.media.stopMicrophone();
      this.patch({ talking: false });
      return;
    }
    const token = ++this.talkToken;
    this.talkPending = true;
    try {
      await this.media.startMicrophone();
      if (this.disposed) {
        this.talkPending = false;
        this.media.stopMicrophone();
        return;
      }
      if (token !== this.talkToken) {
        if (!this.state.talking) {
          this.media.stopMicrophone();
        }
        return;
      }
      this.talkPending = false;
      this.patch({ talking: true });
    } catch (problem) {
      if (token === this.talkToken) {
        this.talkPending = false;
        if (!this.disposed) {
          this.fail(problem);
        }
      }
    }
  }

  setDeviceVideo(next: boolean): void {
    if (next === this.state.deviceVideo) {
      return;
    }
    this.patch({ deviceVideo: next });
    this.applyVideoLane();
  }

  async setRemote(next: boolean): Promise<void> {
    if (next === this.state.remote) {
      return;
    }
    this.setError(null);
    if (!next) {
      if (this.recorder && this.recorder.state !== 'inactive') {
        this.stopCameraRecording();
      }
      this.media.stopCamera();
      this.attachPreview(null);
      this.patch({ remote: false });
      this.applyVideoLane();
      return;
    }
    try {
      const stream = await this.media.startCamera();
      if (this.disposed) {
        this.media.stopCamera();
        return;
      }
      this.attachPreview(stream);
      this.media.startCameraFrames();
      this.patch({ remote: true });
      this.applyVideoLane();
    } catch (problem) {
      this.fail(problem);
    }
  }

  setVideoTier(next: ResourceTier): void {
    if (next === this.state.videoTier) {
      return;
    }
    this.patch({ videoTier: next });
    if (this.state.deviceVideo) {
      this.applyVideoLane();
    }
  }

  setRemoteTier(next: ResourceTier): void {
    if (next === this.state.remoteTier) {
      return;
    }
    this.patch({ remoteTier: next });
    if (this.state.remote) {
      this.applyVideoLane();
    }
  }

  /** Changes the device stream's resolution, JPEG quality or colour plane. */
  setCameraSettings(patch: Partial<VideoSettings>): void {
    const next = { ...this.state.cameraSettings, ...patch };
    this.patch({ cameraSettings: next });
    if (this.state.deviceVideo || this.state.remote) {
      this.applyVideoLane();
    }
  }

  /** Changes the browser uplink's resolution, JPEG quality or colour plane. */
  setRemoteSettings(patch: Partial<VideoSettings>): void {
    const next = { ...this.state.remoteSettings, ...patch };
    this.patch({ remoteSettings: next });
    this.media.setCameraSettings(next);
  }

  private applyVideoLane(): void {
    if (this.disposed) {
      return;
    }
    if (this.state.deviceVideo || this.state.remote) {
      const camera = this.state.cameraSettings;
      const geometry = videoGeometry(camera.resolution);
      this.videoOpen = true;
      this.session.openVideo({
        video: this.state.deviceVideo,
        remote: this.state.remote,
        videoTier: this.state.videoTier,
        remoteTier: this.state.remoteTier,
        cameraWidth: geometry.width,
        cameraHeight: geometry.height,
        cameraQuality: camera.quality,
        cameraFormat: camera.format,
      });
      return;
    }
    if (this.videoOpen) {
      this.videoOpen = false;
      this.session.closeVideo();
    }
  }

  setAudioConfig(config: AudioConfig): void {
    this.patch({ audioConfig: config });
    this.media.setAudioConfig(config);
  }

  setPlayVolume(percent: number): void {
    this.patch({ playVolume: percent });
    this.media.setPlaybackVolume(percent);
  }

  /** Live speaker spectrum while listening; empty when no audio is playing. */
  readSpectrum(bands = 24): number[] {
    return this.media.readSpectrum(bands);
  }

  private metaSnapshot(): PlaylistMetaInput {
    return {
      nextTrackId: this.nextTrackId,
      playMode: this.state.playMode,
      currentTrackId: this.state.currentTrackId,
      selectedTrackId: this.state.selectedTrackId,
    };
  }

  private availabilityMap(): Record<number, TrackAvailability> {
    const map: Record<number, TrackAvailability> = {};
    for (const track of this.tracks) {
      if (track.availability !== 'ready') {
        map[track.id] = track.availability;
      }
    }
    return map;
  }

  private persistReady(): boolean {
    return (
      this.persistence.available &&
      this.state.playlistReady &&
      !this.forgotten
    );
  }

  private enqueuePersist(work: () => Promise<number>): void {
    const generation = this.playlistGeneration;
    this.persistQueue = this.persistQueue.then(async () => {
      if (
        this.forgotten ||
        !this.persistence.available ||
        generation !== this.playlistGeneration
      ) {
        return;
      }
      try {
        const revision = await work();
        if (generation !== this.playlistGeneration || this.forgotten) {
          return;
        }
        this.playlistRevision = revision;
        if (this.state.playlistError !== null) {
          this.patch({ playlistError: null });
        }
      } catch (error) {
        if (generation !== this.playlistGeneration || this.forgotten) {
          return;
        }
        if (error instanceof PlaylistConflictError) {
          this.playlistGeneration += 1;
          await this.reloadAfterConflict();
          if (!this.disposed && !this.forgotten) {
            flashFeedback(this.deviceId, 'media.playlistConflict', 'warn');
          }
          return;
        }
        if (!this.disposed) {
          this.patch({ playlistError: 'storage' });
          flashFeedback(this.deviceId, 'media.playlistSaveFailed', 'warn');
        }
      }
    });
  }

  private async hydrate(): Promise<void> {
    const generation = this.playlistGeneration;
    try {
      const loaded = await this.persistence.load(this.deviceId);
      if (
        this.disposed ||
        this.forgotten ||
        generation !== this.playlistGeneration
      ) {
        return;
      }
      if (this.pendingClear) {
        this.pendingClear = false;
        this.playlistRevision = loaded.revision;
        const revision = loaded.revision;
        this.patch({ playlistReady: true });
        this.enqueuePersist(() =>
          this.persistence.clear(this.deviceId, revision),
        );
        return;
      }
      this.restoreLoaded(loaded);
    } catch {
      if (
        this.disposed ||
        this.forgotten ||
        generation !== this.playlistGeneration
      ) {
        return;
      }
      this.patch({ playlistReady: true, playlistError: 'storage' });
      flashFeedback(this.deviceId, 'media.playlistLoadFailed', 'warn');
      if (this.pendingClear) {
        this.pendingClear = false;
        this.enqueuePersist(() =>
          this.persistence.clear(this.deviceId, null),
        );
      }
    }
  }

  private restoreLoaded(loaded: LoadedPlaylist): void {
    this.media.stopFile();
    this.fileToken += 1;
    this.preparing = null;
    this.tracks = loaded.tracks.map((track) => ({
      id: track.id,
      name: track.name,
      path: track.path,
      file: track.availability === 'ready' ? track.file : null,
      availability: track.availability,
    }));
    this.playlistRevision = loaded.revision;
    this.nextTrackId = Math.max(
      loaded.nextTrackId,
      ...this.tracks.map((track) => track.id + 1),
      1,
    );
    this.shuffleQueue = [];
    this.shuffleHistory = [];
    this.shuffleFuture = [];
    const validId = (id: number | null) =>
      id !== null && this.tracks.some((track) => track.id === id) ? id : null;
    const currentTrackId = validId(loaded.currentTrackId);
    const selectedTrackId = validId(loaded.selectedTrackId) ?? currentTrackId;
    const current =
      currentTrackId === null ? undefined : this.trackById(currentTrackId);
    const file =
      current && current.availability === 'ready' ? current.file : null;
    this.patch({
      ...FILE_CLEARED,
      playlist: this.playlistMeta(),
      playlistAvailability: this.availabilityMap(),
      playlistReady: true,
      playlistError: null,
      currentTrackId,
      selectedTrackId,
      playMode: loaded.playMode,
      file,
      fileName: current ? current.name : null,
    });
    if (current && file) {
      this.previewWaveform(current);
    }
  }

  private async reloadAfterConflict(): Promise<void> {
    try {
      const loaded = await this.persistence.load(this.deviceId);
      if (this.disposed || this.forgotten) {
        return;
      }
      this.restoreLoaded(loaded);
    } catch {
      if (!this.disposed) {
        this.patch({ playlistError: 'storage' });
      }
    }
  }

  /** Queues forced removal of the stored playlist when this device leaves the list. */
  forgetPlaylist(): void {
    if (this.forgotten) {
      return;
    }
    this.forgotten = true;
    this.playlistGeneration += 1;
    if (!this.persistence.available) {
      return;
    }
    const clear = async () => {
      try {
        await this.persistence.clear(this.deviceId, null);
      } catch {
        // Device removal still proceeds; storage stays best-effort.
      }
    };
    this.persistQueue = this.persistQueue.then(clear, clear);
  }

  private persistMetaChange(): void {
    if (!this.persistReady()) {
      return;
    }
    const meta = this.metaSnapshot();
    this.enqueuePersist(() =>
      this.persistence.updateMeta(
        this.deviceId,
        this.playlistRevision,
        meta,
      ),
    );
  }

  private persistAdd(
    inputs: readonly PlaylistAddInput[],
    meta: PlaylistMetaInput,
  ): void {
    if (!this.persistReady()) {
      return;
    }
    this.enqueuePersist(() =>
      this.persistence.add(
        this.deviceId,
        this.playlistRevision,
        meta,
        inputs,
      ),
    );
  }

  private persistRemove(id: number, meta: PlaylistMetaInput): void {
    if (!this.persistReady()) {
      return;
    }
    this.enqueuePersist(() =>
      this.persistence.removeTrack(
        this.deviceId,
        this.playlistRevision,
        id,
        meta,
      ),
    );
  }

  /** Asks the browser to re-grant read access for one stored handle track. */
  async authorizeTrack(id: number): Promise<boolean> {
    const track = this.tracks.find((item) => item.id === id);
    if (!track) {
      return false;
    }
    if (track.availability === 'ready') {
      return true;
    }
    if (
      track.availability !== 'needs-permission' ||
      !this.persistence.available ||
      this.authorizing.has(id)
    ) {
      return false;
    }
    this.authorizing.add(id);
    try {
      const resolved = await this.persistence.authorize(this.deviceId, id);
      if (this.disposed || this.forgotten) {
        return false;
      }
      const live = this.tracks.find((item) => item.id === id);
      if (!live) {
        return false;
      }
      live.availability = resolved.availability;
      live.file =
        resolved.availability === 'ready' ? resolved.file : null;
      const patch: Partial<MediaSnapshot> = {
        playlistAvailability: this.availabilityMap(),
      };
      if (
        this.state.currentTrackId === id &&
        live.availability === 'ready' &&
        live.file
      ) {
        patch.file = live.file;
        patch.fileName = live.name;
      }
      this.patch(patch);
      if (live.availability === 'ready' && live.file) {
        if (this.state.currentTrackId === id) {
          this.previewWaveform(live);
        }
        return true;
      }
      flashFeedback(
        this.deviceId,
        live.availability === 'missing'
          ? 'media.trackMissing'
          : 'media.permissionDenied',
        'warn',
        undefined,
        { name: live.name },
      );
      return false;
    } catch {
      if (!this.disposed) {
        flashFeedback(
          this.deviceId,
          'media.permissionDenied',
          'warn',
          undefined,
          { name: track.name },
        );
      }
      return false;
    } finally {
      this.authorizing.delete(id);
    }
  }

  private appendEntries(
    entries: readonly AppendEntry[],
    ignored: number,
  ): AddFilesResult {
    if (!this.state.playlistReady) {
      flashFeedback(this.deviceId, 'media.playlistRestoring', 'info');
      return { added: 0, ignored };
    }
    if (entries.length === 0) {
      return { added: 0, ignored };
    }
    const hadTracks = this.tracks.length > 0;
    const picked: QueuedTrack[] = [];
    const inputs: PlaylistAddInput[] = [];
    for (const entry of [...entries].sort(compareTracks)) {
      const id = this.nextTrackId++;
      picked.push({
        id,
        name: entry.name,
        path: entry.path,
        file: entry.file,
        availability: 'ready',
      });
      inputs.push({
        id,
        name: entry.name,
        path: entry.path,
        file: entry.file,
        ...(entry.handle ? { handle: entry.handle } : {}),
        ...(entry.root ? { root: entry.root } : {}),
      });
    }
    this.tracks.push(...picked);
    if (!hadTracks) {
      const first = picked[0]!;
      if (this.state.playMode === 'shuffle') {
        this.shuffleQueue = this.shuffleIds(
          picked.slice(1).map((track) => track.id),
        );
        this.shuffleHistory = [];
        this.shuffleFuture = [];
      }
      this.patch({
        ...FILE_CLEARED,
        playlist: this.playlistMeta(),
        playlistAvailability: this.availabilityMap(),
        currentTrackId: first.id,
        selectedTrackId: first.id,
        file: first.file,
        fileName: first.name,
      });
      if (first.file) {
        this.previewWaveform(first);
      }
    } else {
      if (this.state.playMode === 'shuffle') {
        this.shuffleQueue.push(
          ...this.shuffleIds(picked.map((track) => track.id)),
        );
      }
      this.patch({ playlist: this.playlistMeta() });
    }
    this.persistAdd(inputs, this.metaSnapshot());
    flashFeedback(this.deviceId, 'media.addedTracks', 'ok', 3200, {
      added: picked.length,
      ignored,
    });
    return { added: picked.length, ignored };
  }

  /** Appends files that came from `<input>` or drag/drop and keeps only metadata + Blob. */
  addFiles(files: readonly File[] | FileList | null): AddFilesResult {
    const list = Array.from(files ?? []);
    const audio = list.filter(isAudioFile);
    const ignored = list.length - audio.length;
    if (audio.length === 0) {
      if (list.length === 0) {
        flashFeedback(this.deviceId, 'media.emptyFolder', 'info');
      } else {
        flashFeedback(this.deviceId, 'media.noAudioFiles', 'warn', undefined, {
          ignored,
        });
      }
      return { added: 0, ignored };
    }
    if (!this.state.playlistReady) {
      flashFeedback(this.deviceId, 'media.playlistRestoring', 'info');
      return { added: 0, ignored };
    }
    return this.appendEntries(
      audio.map((file) => ({
        file,
        name: file.name,
        path: trackPath(file),
      })),
      ignored,
    );
  }

  /** Appends picked File System Access handles, falling back per file when unsupported. */
  addPickedSelection(
    selection: PickedSelection,
    kind: 'files' | 'folder' = 'files',
  ): AddFilesResult {
    const ignored = selection.ignored;
    if (!this.state.playlistReady) {
      flashFeedback(this.deviceId, 'media.playlistRestoring', 'info');
      return { added: 0, ignored };
    }
    if (selection.files.length === 0) {
      if (ignored > 0) {
        flashFeedback(this.deviceId, 'media.noAudioFiles', 'warn', undefined, {
          ignored,
        });
      } else if (kind === 'folder') {
        flashFeedback(this.deviceId, 'media.emptyFolder', 'info');
      }
      return { added: 0, ignored };
    }
    return this.appendEntries(
      selection.files.map((entry) => ({
        file: entry.file,
        name: entry.file.name,
        path: pickedPath(entry),
        handle: entry.handle,
        ...(entry.root ? { root: entry.root } : {}),
      })),
      ignored,
    );
  }

  /** Backwards-compatible count for callers that do not need the ignored tally. */
  chooseFiles(files: readonly File[] | FileList | null): number {
    return this.addFiles(files).added;
  }

  /** Keeps the old single-file callers working without a second playlist code path. */
  chooseFile(file: File | null): void {
    this.addFiles(file ? [file] : null);
  }

  /** Highlights one row without changing playback, progress or the loaded track. */
  selectTrack(id: number): void {
    if (!this.tracks.some((item) => item.id === id)) {
      return;
    }
    if (this.state.selectedTrackId === id) {
      return;
    }
    this.patch({ selectedTrackId: id });
    this.persistMetaChange();
  }

  /** Double-click or the row play button: switches immediately and starts playback. */
  playTrack(id: number): void {
    const track = this.tracks.find((item) => item.id === id);
    if (!track || track.availability !== 'ready' || !track.file) {
      return;
    }
    if (this.state.currentTrackId === id) {
      if (this.state.selectedTrackId !== id) {
        this.patch({ selectedTrackId: id });
        this.persistMetaChange();
      }
      if (this.state.filePlaying || this.state.filePreparing) {
        return;
      }
      if (
        this.state.file &&
        this.state.filePosition > 0 &&
        this.state.filePosition < 100
      ) {
        void this.toggleFile();
        return;
      }
      void this.playFile();
      return;
    }
    if (this.state.playMode === 'shuffle') {
      const current = this.state.currentTrackId;
      this.removeFromShuffleQueues(id);
      this.shuffleFuture = [];
      if (current !== null) {
        this.pushShuffleHistory(current);
      }
    }
    this.switchTrack(track, true);
  }

  setPlayMode(mode: PlayMode): void {
    if (this.state.playMode === mode) {
      return;
    }
    this.shuffleQueue = [];
    this.shuffleHistory = [];
    this.shuffleFuture = [];
    if (mode === 'shuffle') {
      const current = this.state.currentTrackId;
      const ids = this.tracks
        .filter((track) => this.isPlayable(track))
        .map((track) => track.id)
        .filter((id) => id !== current);
      this.shuffleQueue = this.shuffleIds(ids);
    }
    this.patch({ playMode: mode });
    this.persistMetaChange();
  }

  private isPlayable(track: QueuedTrack): boolean {
    return track.availability === 'ready' && track.file !== null;
  }

  private playableIds(): Set<number> {
    return new Set(
      this.tracks
        .filter((track) => this.isPlayable(track))
        .map((track) => track.id),
    );
  }

  /** Linear previous/next target, skipping unavailable tracks and wrapping only in repeat-all. */
  private linearStepTarget(delta: -1 | 1): QueuedTrack | null {
    const total = this.tracks.length;
    if (total === 0) {
      return null;
    }
    const currentId = this.state.currentTrackId;
    const index =
      currentId === null
        ? -1
        : this.tracks.findIndex((track) => track.id === currentId);
    if (index < 0) {
      return null;
    }
    const wrap = this.state.playMode === 'repeat-all';
    for (let step = 1; step <= total; step += 1) {
      let nextIndex = index + delta * step;
      if (wrap) {
        nextIndex = ((nextIndex % total) + total) % total;
      } else if (nextIndex < 0 || nextIndex >= total) {
        return null;
      }
      const candidate = this.tracks[nextIndex];
      if (candidate && this.isPlayable(candidate)) {
        return candidate;
      }
    }
    return null;
  }

  /** Whether the previous/next control has somewhere to go in the current mode. */
  canStepTrack(delta: -1 | 1): boolean {
    if (this.tracks.length === 0) {
      return false;
    }
    if (this.state.playMode === 'shuffle') {
      const alive = this.playableIds();
      if (alive.size === 0) {
        return false;
      }
      if (delta === 1) {
        return true;
      }
      return this.shuffleHistory.some(
        (id) => alive.has(id) && id !== this.state.currentTrackId,
      );
    }
    return this.linearStepTarget(delta) !== null;
  }

  stepTrack(delta: -1 | 1): void {
    if (this.tracks.length === 0) {
      return;
    }
    const play = this.state.filePlaying;
    const currentId = this.state.currentTrackId;
    if (this.state.playMode === 'shuffle') {
      const nextId =
        delta === 1
          ? this.takeShuffleNext(currentId)
          : this.previousShuffleId(currentId);
      const next = nextId === null ? undefined : this.trackById(nextId);
      if (next && this.isPlayable(next)) {
        this.switchTrack(next, play);
      }
      return;
    }
    const next = this.linearStepTarget(delta);
    if (next) {
      this.switchTrack(next, play);
    }
  }

  /** Removes one queued file; removing the current one stops and picks a neighbour. */
  removeTrack(id: number): void {
    const index = this.tracks.findIndex((item) => item.id === id);
    if (index < 0) {
      return;
    }
    const current = this.state.currentTrackId === id;
    const selected = this.state.selectedTrackId === id;
    this.tracks.splice(index, 1);
    this.removeFromShuffleQueues(id);
    if (!current) {
      const patch: Partial<MediaSnapshot> = {
        playlist: this.playlistMeta(),
        playlistAvailability: this.availabilityMap(),
      };
      if (selected) {
        patch.selectedTrackId = this.state.currentTrackId;
      }
      this.patch(patch);
      this.persistRemove(id, this.metaSnapshot());
      return;
    }
    this.media.stopFile();
    this.fileToken += 1;
    this.preparing = null;
    let next: QueuedTrack | undefined;
    if (this.state.playMode === 'shuffle') {
      const nextId = this.takeShuffleNext(id, false);
      const candidate = nextId === null ? undefined : this.trackById(nextId);
      if (candidate && this.isPlayable(candidate)) {
        next = candidate;
      }
    }
    if (!next) {
      for (let step = 0; step < this.tracks.length && !next; step += 1) {
        const right = this.tracks[index + step];
        if (right && this.isPlayable(right)) {
          next = right;
          break;
        }
        if (step > 0) {
          const left = this.tracks[index - step];
          if (left && this.isPlayable(left)) {
            next = left;
          }
        }
      }
    }
    if (!next) {
      const patch: Partial<MediaSnapshot> = {
        ...FILE_CLEARED,
        playlist: this.playlistMeta(),
        playlistAvailability: this.availabilityMap(),
        currentTrackId: null,
        selectedTrackId: null,
        file: null,
        fileName: null,
      };
      this.patch(patch);
      this.persistRemove(id, this.metaSnapshot());
      return;
    }
    this.patch({
      ...FILE_CLEARED,
      playlist: this.playlistMeta(),
      playlistAvailability: this.availabilityMap(),
      currentTrackId: next.id,
      selectedTrackId: next.id,
      file: next.file,
      fileName: next.name,
    });
    if (next.file) {
      this.previewWaveform(next);
    }
    this.persistRemove(id, this.metaSnapshot());
  }

  async playFile(): Promise<void> {
    const file = this.state.file;
    const id = this.state.currentTrackId;
    if (!file || id === null) {
      return;
    }
    const token = ++this.fileToken;
    this.preparing = { id, token };
    this.setError(null);
    this.patch({ filePreparing: true });
    try {
      this.media.startPlayback();
      await this.media.playFile(file);
      if (
        this.disposed ||
        token !== this.fileToken ||
        this.state.currentTrackId !== id
      ) {
        return;
      }
      this.preparing = null;
      this.patch({ filePlaying: true, filePreparing: false });
    } catch (problem) {
      if (
        this.disposed ||
        token !== this.fileToken ||
        this.state.currentTrackId !== id
      ) {
        return;
      }
      this.preparing = null;
      this.patch({ filePreparing: false });
      this.fail(problem);
    }
  }

  async toggleFile(): Promise<void> {
    if (this.state.filePreparing) {
      return;
    }
    if (this.state.filePlaying) {
      this.media.pauseFile();
      return;
    }
    if (this.state.filePosition > 0 && this.state.filePosition < 100) {
      this.media.resumeFile();
      return;
    }
    await this.playFile();
  }

  stopFile(): void {
    this.fileToken += 1;
    this.preparing = null;
    this.media.stopFile();
    this.patch({ ...FILE_HALTED });
  }

  /** Stops file playback and drops the whole playlist when its source card is removed. */
  clearFile(): void {
    this.fileToken += 1;
    this.preparing = null;
    this.tracks = [];
    this.shuffleQueue = [];
    this.shuffleHistory = [];
    this.shuffleFuture = [];
    this.authorizing.clear();
    this.media.stopFile();
    this.patch({
      ...FILE_CLEARED,
      playlist: [],
      playlistAvailability: {},
      currentTrackId: null,
      selectedTrackId: null,
      file: null,
      fileName: null,
    });
    if (!this.persistence.available || this.forgotten) {
      return;
    }
    if (!this.state.playlistReady) {
      this.pendingClear = true;
      return;
    }
    this.enqueuePersist(() =>
      this.persistence.clear(this.deviceId, this.playlistRevision),
    );
  }

  private switchTrack(track: QueuedTrack, play: boolean): void {
    if (!track.file) {
      return;
    }
    this.media.stopFile();
    this.fileToken += 1;
    this.preparing = null;
    this.patch({
      ...FILE_CLEARED,
      currentTrackId: track.id,
      selectedTrackId: track.id,
      file: track.file,
      fileName: track.name,
    });
    this.persistMetaChange();
    if (play) {
      void this.playFile();
    } else {
      this.previewWaveform(track);
    }
  }

  private trackById(id: number): QueuedTrack | undefined {
    return this.tracks.find((track) => track.id === id);
  }

  private playlistMeta(): PlaylistTrack[] {
    return this.tracks.map(({ id, name, path }) => ({ id, name, path }));
  }

  private shuffleIds(ids: readonly number[]): number[] {
    const next = [...ids];
    for (let index = next.length - 1; index > 0; index -= 1) {
      const swap = Math.floor(Math.random() * (index + 1));
      [next[index], next[swap]] = [next[swap]!, next[index]!];
    }
    return next;
  }

  private pushShuffleHistory(id: number): void {
    if (this.shuffleHistory[this.shuffleHistory.length - 1] === id) {
      return;
    }
    this.shuffleHistory.push(id);
    if (this.shuffleHistory.length > 200) {
      this.shuffleHistory.splice(0, this.shuffleHistory.length - 200);
    }
  }

  private removeFromShuffleHistory(id: number): void {
    this.shuffleHistory = this.shuffleHistory.filter((item) => item !== id);
  }

  private removeFromShuffleQueues(id: number): void {
    this.shuffleQueue = this.shuffleQueue.filter((item) => item !== id);
    this.shuffleFuture = this.shuffleFuture.filter((item) => item !== id);
    this.removeFromShuffleHistory(id);
  }

  private takeShuffleNext(
    currentId: number | null,
    recordHistory = true,
  ): number | null {
    const alive = this.playableIds();
    while (this.shuffleFuture.length > 0) {
      const id = this.shuffleFuture.pop()!;
      if (alive.has(id) && id !== currentId) {
        if (recordHistory && currentId !== null) {
          this.pushShuffleHistory(currentId);
        }
        return id;
      }
    }
    while (this.shuffleQueue.length > 0) {
      const id = this.shuffleQueue.shift()!;
      if (alive.has(id) && id !== currentId) {
        if (recordHistory && currentId !== null) {
          this.pushShuffleHistory(currentId);
        }
        return id;
      }
    }
    if (alive.size === 0) {
      return null;
    }
    const ids = this.shuffleIds([...alive]);
    if (ids.length > 1 && ids[0] === currentId) {
      const swap = 1 + Math.floor(Math.random() * (ids.length - 1));
      [ids[0], ids[swap]] = [ids[swap]!, ids[0]!];
    }
    this.shuffleQueue = ids;
    this.shuffleFuture = [];
    if (recordHistory && currentId !== null) {
      this.pushShuffleHistory(currentId);
    }
    return this.shuffleQueue.shift() ?? null;
  }

  private previousShuffleId(currentId: number | null): number | null {
    const alive = this.playableIds();
    while (this.shuffleHistory.length > 0) {
      const id = this.shuffleHistory.pop()!;
      if (alive.has(id) && id !== currentId) {
        if (currentId !== null) {
          this.shuffleFuture.push(currentId);
        }
        return id;
      }
    }
    return null;
  }

  /** Envelope for a selected but not playing track; playback supplies its own later. */
  private previewWaveform(track: QueuedTrack): void {
    const file = track.file;
    if (!file) {
      return;
    }
    const token = this.fileToken;
    void this.media
      .fileWaveform(file)
      .then((values) => {
        if (
          !this.disposed &&
          token === this.fileToken &&
          this.state.currentTrackId === track.id
        ) {
          this.patch({ fileEnvelope: values });
        }
      })
      .catch(() => undefined);
  }

  private onFileEnded(): void {
    if (this.disposed) {
      return;
    }
    this.preparing = null;
    this.patch({ ...FILE_HALTED });
    if (!this.connected) {
      return;
    }
    const currentId = this.state.currentTrackId;
    if (currentId === null) {
      return;
    }
    const mode = this.state.playMode;
    if (mode === 'repeat-one') {
      if (this.trackById(currentId)) {
        void this.playFile();
      }
      return;
    }
    if (mode === 'shuffle') {
      const nextId = this.takeShuffleNext(currentId);
      const next = nextId === null ? undefined : this.trackById(nextId);
      if (next && this.isPlayable(next)) {
        this.switchTrack(next, true);
      }
      return;
    }
    if (mode === 'repeat-all' || mode === 'order') {
      const next = this.linearStepTarget(1);
      if (next) {
        this.switchTrack(next, true);
      }
    }
  }

  seekFile(ratio: number): void {
    this.media.seekFile(ratio);
  }

  fileAnalysis(): FileAnalysis | null {
    return this.media.fileAnalysis();
  }

  setDeviceVolume(volume: number): void {
    this.session.sendMedia({ volume });
  }

  startRecording(): boolean {
    this.setError(null);
    if (this.state.recordingPlayback !== null) {
      this.stopRecordingPlayback();
    }
    const ok = this.session.sendAction({ op: 'recording', action: 'start' });
    if (ok) {
      this.patch({ deviceRecording: true });
    }
    return ok;
  }

  stopRecording(): boolean {
    this.setError(null);
    const ok = this.session.sendAction({ op: 'recording', action: 'stop' });
    this.patch({ deviceRecording: false });
    return ok;
  }

  toggleRecording(): boolean {
    return this.state.deviceRecording
      ? this.stopRecording()
      : this.startRecording();
  }

  deleteRecording(id: number): boolean {
    this.setError(null);
    const ok = this.session.sendAction({
      op: 'recording',
      action: 'delete',
      id,
    });
    if (!ok) {
      return false;
    }
    this.recordingBytes.delete(id);
    if (this.state.localRecordingPlayback === id) {
      this.stopRecordingLocalPlayback();
    }
    if (this.pendingDownload?.id === id) {
      this.pendingDownload = null;
      this.patch({ recordingDownload: null });
    }
    if (this.state.recordingPlayback === id) {
      this.patch({ recordingPlayback: null });
    }
    return true;
  }

  /** Asks the device to rescan its recording store and publish the latest list. */
  refreshRecordings(): boolean {
    this.setError(null);
    return this.session.sendAction({ op: 'recording', action: 'refresh' });
  }

  /** Plays a saved recording through the device speaker; an active recording blocks it. */
  playRecording(id: number): boolean {
    this.setError(null);
    if (this.state.deviceRecording) {
      return false;
    }
    if (this.state.listening) {
      this.setListening(false);
    }
    this.stopRecordingLocalPlayback();
    const ok = this.session.sendAction({ op: 'recording', action: 'play', id });
    if (ok) {
      this.patch({ recordingPlayback: id });
    }
    return ok;
  }

  stopRecordingPlayback(): boolean {
    this.setError(null);
    const ok = this.session.sendAction({ op: 'recording', action: 'stopPlay' });
    this.patch({ recordingPlayback: null });
    return ok;
  }

  /** Plays a saved recording in this browser, fetching it first when not cached yet. */
  playRecordingLocal(id: number): boolean {
    this.setError(null);
    if (this.state.localRecordingPlayback === id) {
      return true;
    }
    if (
      this.state.recordingPlayback !== null &&
      !this.stopRecordingPlayback()
    ) {
      return false;
    }
    this.localToken += 1;
    const token = this.localToken;
    this.media.stopLocalRecording();
    this.patch({ localRecordingPlayback: id });
    const cached = this.recordingBytes.get(id);
    if (cached) {
      this.startLocalRecording(id, cached, token);
      return true;
    }
    if (this.pendingDownload?.id === id) {
      // Reuse the stream already in flight; completion starts playback if still requested.
      this.pendingDownload.playOnComplete = true;
      if (this.pendingDownload.purpose === 'local') {
        this.patch({
          recordingDownload: {
            id,
            received: this.pendingDownload.received,
            total: this.pendingDownload.total,
          },
        });
      }
      return true;
    }
    const ok = this.session.sendAction({
      op: 'recording',
      action: 'download',
      id,
    });
    if (!ok) {
      this.localToken += 1;
      this.patch({ localRecordingPlayback: null });
      return false;
    }
    this.pendingDownload = {
      id,
      purpose: 'local',
      playOnComplete: true,
      total: 0,
      received: 0,
      chunks: new Map(),
    };
    this.patch({ recordingDownload: { id, received: 0, total: 0 } });
    return true;
  }

  stopRecordingLocalPlayback(): void {
    this.setError(null);
    this.localToken += 1;
    this.media.stopLocalRecording();
    if (this.pendingDownload?.purpose === 'local') {
      this.patch({ recordingDownload: null });
    }
    if (this.state.localRecordingPlayback !== null) {
      this.patch({ localRecordingPlayback: null });
    }
  }

  private startLocalRecording(
    id: number,
    bytes: Uint8Array,
    token: number,
  ): void {
    if (
      this.disposed ||
      token !== this.localToken ||
      this.state.localRecordingPlayback !== id
    ) {
      return;
    }
    void this.media.playLocalRecording(bytes).catch((problem) => {
      if (
        this.disposed ||
        token !== this.localToken ||
        this.state.localRecordingPlayback !== id
      ) {
        return;
      }
      this.localToken += 1;
      this.media.stopLocalRecording();
      this.patch({ localRecordingPlayback: null });
      this.fail(problem);
    });
  }

  private onLocalRecordingEnded(): void {
    if (this.disposed) {
      return;
    }
    this.localToken += 1;
    if (this.state.localRecordingPlayback !== null) {
      this.patch({ localRecordingPlayback: null });
    }
  }

  downloadRecording(id: number, format: RecordingFormat = 'wav'): boolean {
    this.setError(null);
    const ok = this.session.sendAction({
      op: 'recording',
      action: 'download',
      id,
    });
    if (ok) {
      this.pendingDownload = {
        id,
        purpose: 'download',
        format,
        playOnComplete: false,
        total: 0,
        received: 0,
        chunks: new Map(),
      };
      this.patch({
        recordingDownload: { id, received: 0, total: 0 },
        downloadedRecording: null,
      });
    }
    return ok;
  }

  clearDownloadedRecording(): void {
    if (this.state.downloadedRecording !== null) {
      this.patch({ downloadedRecording: null });
    }
  }

  private onRecordingChunk(chunk: RecordingChunk): void {
    const pending = this.pendingDownload;
    if (!pending || chunk.id !== pending.id) {
      return;
    }
    const showProgress =
      pending.purpose === 'download' ||
      this.state.localRecordingPlayback === pending.id;
    if (chunk.data.length > 0) {
      pending.chunks.set(chunk.offset, chunk.data);
      pending.received += chunk.data.length;
    }
    const total = chunk.total || pending.total;
    pending.total = total;
    if (chunk.data.length === 0 && chunk.offset >= total) {
      const parts = [...pending.chunks.entries()]
        .sort((left, right) => left[0] - right[0])
        .map(([, data]) => data);
      const size = parts.reduce((sum, data) => sum + data.length, 0);
      const bytes = new Uint8Array(size);
      let at = 0;
      for (const part of parts) {
        bytes.set(part, at);
        at += part.length;
      }
      this.pendingDownload = null;
      this.recordingBytes.set(pending.id, bytes);
      this.patch({
        recordingDownload: null,
        ...(pending.purpose === 'download'
          ? {
              downloadedRecording: {
                id: pending.id,
                bytes,
                total: size,
                format: pending.format ?? 'wav',
              },
            }
          : {}),
      });
      if (
        pending.playOnComplete &&
        this.state.localRecordingPlayback === pending.id
      ) {
        this.startLocalRecording(pending.id, bytes, this.localToken);
      }
      return;
    }
    if (showProgress) {
      this.patch({
        recordingDownload: {
          id: pending.id,
          received: pending.received,
          total,
        },
      });
    }
  }

  private onFileProgress(status: FileStatus | null): void {
    if (!status) {
      this.patch({
        ...FILE_HALTED,
        filePreparing: this.preparing !== null,
      });
      return;
    }
    const percent =
      status.total === 0 ? 0 : Math.round((status.sent / status.total) * 100);
    this.patch({
      filePlaying: status.playing,
      filePosition: percent,
      fileElapsed: status.sent * status.frameMs,
      fileTotal: status.total * status.frameMs,
      fileLevel: status.playing ? this.media.fileLevel : 0,
    });
  }

  /** Stops every local task; sends device releases only for lanes this controller opened. */
  private stopAll(send: boolean): boolean {
    if (this.recorder && this.recorder.state !== 'inactive') {
      this.stopCameraRecording();
    }
    this.talkToken += 1;
    this.talkPending = false;
    this.media.stopMicrophone();
    this.media.stopCamera();
    this.fileToken += 1;
    this.preparing = null;
    this.media.stopFile();
    this.media.stopPlayback();
    this.media.stopLocalRecording();
    this.localToken += 1;
    this.attachPreview(null);
    const hadAudio =
      this.audioSent ||
      this.captureSent ||
      this.session.getSnapshot().state?.audio === 1;
    const hadVideo = this.videoOpen;
    const hadRecording = this.state.deviceRecording;
    const hadPlayback = this.state.recordingPlayback !== null;
    this.audioSent = false;
    this.captureSent = false;
    this.videoOpen = false;
    this.pendingDownload = null;
    let ok = true;
    if (send) {
      if (hadAudio) {
        ok = this.session.sendMedia({ audio: false }) && ok;
      }
      if (hadVideo) {
        this.session.closeVideo();
      }
      if (hadRecording) {
        ok = this.session.sendAction({ op: 'recording', action: 'stop' }) && ok;
      }
      if (hadPlayback) {
        ok = this.session.sendAction({ op: 'recording', action: 'stopPlay' }) && ok;
      }
    }
    this.patch({
      listening: false,
      talking: false,
      deviceVideo: false,
      remote: false,
      cameraRecording: false,
      ...FILE_HALTED,
      deviceRecording: false,
      recordingPlayback: null,
      localRecordingPlayback: null,
      recordingDownload: null,
      downloadedRecording: null,
    });
    return ok;
  }

  /** Stops every task explicitly, releases open device lanes and turns the lights off. */
  stopAllTasks(serverMode?: ServerStopMode): 'stopped' | 'failed' {
    if (this.disposed) {
      return 'stopped';
    }
    let ok = this.stopAll(true);
    const state = this.session.getSnapshot().state;
    if (state) {
      for (const action of lightActions(state, false)) {
        ok = this.session.sendAction(action) && ok;
      }
      if (state.server?.serving) {
        const mode = serverMode ?? preferredServerStopMode(state);
        ok = this.session.sendAction(serverStopAction(mode)) && ok;
      }
    }
    return ok ? 'stopped' : 'failed';
  }

  stopTask(task: MediaTask, serverMode?: ServerStopMode): void {
    if (this.disposed) {
      return;
    }
    switch (task) {
      case 'listen':
        this.setListening(false);
        break;
      case 'talk':
        void this.setTalking(false);
        break;
      case 'recording':
        this.stopCapture();
        break;
      case 'deviceVideo':
        this.setDeviceVideo(false);
        break;
      case 'remote':
        void this.setRemote(false);
        break;
      case 'file':
        this.stopFile();
        break;
      case 'playback':
        // Firmware playback has no stop verb; muting silences it immediately.
        void this.session.sendAction({
          op: 'playback',
          action: 'mute',
          muted: true,
        });
        break;
      case 'deviceRecording':
        this.stopRecording();
        break;
      case 'deviceRecordingPlayback':
        this.stopRecordingPlayback();
        break;
      case 'localRecordingPlayback':
        this.stopRecordingLocalPlayback();
        break;
      case 'lamp': {
        const state = this.session.getSnapshot().state;
        if (state) {
          for (const action of lampOffActions(state)) {
            this.session.sendAction(action);
          }
        }
        break;
      }
      case 'glow': {
        const state = this.session.getSnapshot().state;
        const action = state ? screenGlowOffAction(state) : null;
        if (action) {
          this.session.sendAction(action);
        }
        break;
      }
      case 'backlight': {
        const state = this.session.getSnapshot().state;
        if (state && screenBacklightActive(state)) {
          this.session.sendAction(backlightAction(0));
        }
        break;
      }
      case 'server': {
        const state = this.session.getSnapshot().state;
        const mode = serverMode ?? (state ? preferredServerStopMode(state) : 'pause');
        this.session.sendAction(serverStopAction(mode));
        break;
      }
    }
  }

  dispose(): void {
    if (this.disposed) {
      return;
    }
    this.stopAll(true);
    this.disposed = true;
    if (this.recorder && this.recorder.state !== 'inactive') {
      this.recorder.onstop = null;
      this.recorder.stop();
    }
    this.recorder = null;
    this.fileToken += 1;
    this.preparing = null;
    this.tracks = [];
    this.shuffleQueue = [];
    this.shuffleHistory = [];
    this.shuffleFuture = [];
    this.recordingBytes.clear();
    if (this.state.cameraClip) {
      URL.revokeObjectURL(this.state.cameraClip.url);
    }
    window.removeEventListener('pagehide', this.onPageHide);
    this.unsubscribeSession();
    this.unsubscribeBinary();
    this.unsubscribeVideo();
    this.session.clearFields('media');
    this.media.close();
    this.listeners.clear();
  }
}

function sameRecordings(
  left: readonly Recording[],
  right: readonly Recording[],
): boolean {
  return (
    left.length === right.length &&
    left.every(
      (item, index) =>
        item.id === right[index]?.id &&
        item.ms === right[index]?.ms &&
        item.bytes === right[index]?.bytes,
    )
  );
}

/** Resets all active tasks, keeping the resident controller available for another page. */
export function stopMediaTasks(controller: MediaController): void {
  controller.stopAllTasks();
}

/** Saves a completed device-recording download as a playable file and clears it from the snapshot. */
export async function consumeDownloadedRecording(
  controller: MediaController,
  scope: string,
): Promise<void> {
  const done = controller.getSnapshot().downloadedRecording;
  if (!done) {
    return;
  }
  // Clear first: the panel effect calls this on every render.
  controller.clearDownloadedRecording();
  const make = (data: Uint8Array, type: string, extension: string) => ({
    blob: new Blob([data.slice().buffer], { type }),
    name: `vanling-recording-${done.id}.${extension}`,
  });
  let saved: { blob: Blob; name: string } | null = null;
  let feedback = 'media.recordingDownloaded';
  const source = () => {
    const recording = controller
      .getSnapshot()
      .recordings.find((item) => item.id === done.id);
    return make(
      encodeVlrRecording(done.id, recording?.ms ?? 0, done.bytes),
      'application/octet-stream',
      'vlr',
    );
  };
  if (done.format === 'vlr') {
    saved = source();
  } else {
    if (done.format === 'wav') {
      try {
        saved = make(await recordingWav(done.bytes), 'audio/wav', 'wav');
      } catch {
        feedback = 'media.recordingWavUnavailable';
      }
    }
    if (saved === null) {
      try {
        saved = make(recordingOgg(done.bytes), 'audio/ogg', 'opus');
      } catch {
        feedback = 'media.recordingDownloadRaw';
        saved = source();
      }
    }
  }
  const { blob, name } = saved;
  try {
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = name;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  } catch {
    // Automatic downloads may be blocked; the state still clears and the inline status reports it.
  }
  flashFeedback(
    scope,
    feedback,
    feedback === 'media.recordingDownloaded' ? 'ok' : 'info',
  );
}

export function useMediaController(session: DeviceSession): MediaController {
  return mediaControllerFor(session);
}

export function useMediaSnapshot(controller: MediaController): MediaSnapshot {
  return useSyncExternalStore(
    controller.subscribe,
    controller.getSnapshot,
    controller.getSnapshot,
  );
}

export function useMediaControllers(): readonly MediaController[] {
  return useSyncExternalStore(
    subscribeControllers,
    getControllers,
    getControllers,
  );
}
