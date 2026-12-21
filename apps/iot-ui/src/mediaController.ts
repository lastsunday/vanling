import { useSyncExternalStore } from 'react';
import {
  DEFAULT_AUDIO_CONFIG,
  MediaSession,
  paintDeviceFrame,
  type AudioConfig,
  type FileAnalysis,
  type FileStatus,
  type RecordingChunk,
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
  | 'backlight';

/** Active tasks for one device; the task bar and matrix both read this projection. */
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
  if (snapshot.filePlaying) {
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
  }
  return tasks;
}

export interface RecordingDownload {
  id: number;
  received: number;
  total: number;
}

export interface DownloadedRecording {
  id: number;
  bytes: Uint8Array;
  total: number;
}

export interface MediaSnapshot {
  revision: number;
  connected: boolean;
  listening: boolean;
  talking: boolean;
  deviceVideo: boolean;
  remote: boolean;
  fps: string;
  audioConfig: AudioConfig;
  playVolume: number;
  cameraRecording: boolean;
  cameraClip: { url: string; name: string } | null;
  file: File | null;
  fileName: string | null;
  fileEnvelope: readonly number[];
  filePlaying: boolean;
  filePosition: number;
  fileElapsed: number;
  fileTotal: number;
  fileLevel: number;
  recordings: readonly Recording[];
  deviceRecording: boolean;
  recordingPlayback: number | null;
  localRecordingPlayback: number | null;
  recordingDownload: RecordingDownload | null;
  downloadedRecording: DownloadedRecording | null;
  error: string | null;
}

const INITIAL: MediaSnapshot = {
  revision: 0,
  connected: false,
  listening: false,
  talking: false,
  deviceVideo: false,
  remote: false,
  fps: '1',
  audioConfig: DEFAULT_AUDIO_CONFIG,
  playVolume: 80,
  cameraRecording: false,
  cameraClip: null,
  file: null,
  fileName: null,
  fileEnvelope: [],
  filePlaying: false,
  filePosition: 0,
  fileElapsed: 0,
  fileTotal: 0,
  fileLevel: 0,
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
export function mediaControllerFor(session: DeviceSession): MediaController {
  const address = session.getEntry().address;
  let controller = controllers.get(address);
  if (!controller) {
    controller = new MediaController(session);
    controllers.set(address, controller);
    publishControllers();
  }
  return controller;
}

/** Stops every task, releases captures and removes the controller for a removed device. */
export function disposeMediaController(address: string): void {
  const controller = controllers.get(address);
  if (!controller) {
    return;
  }
  controllers.delete(address);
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
  private talkToken = 0;
  private talkPending = false;
  private recorder: MediaRecorder | null = null;
  private recorderChunks: Blob[] = [];
  private disposed = false;
  private pendingDownload: {
    id: number;
    purpose: 'download' | 'local';
    playOnComplete: boolean;
    total: number;
    received: number;
    chunks: Map<number, Uint8Array>;
  } | null = null;
  private recordingBytes = new Map<number, Uint8Array>();
  private localToken = 0;

  constructor(session: DeviceSession) {
    this.session = session;
    this.connected = session.getSnapshot().status === 'open';
    this.state = {
      ...INITIAL,
      connected: this.connected,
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
      onFileEnvelope: (values) => this.patch({ fileEnvelope: values }),
      onFileEnded: () => {
        this.patch({
          filePlaying: false,
          filePosition: 0,
          fileElapsed: 0,
          fileLevel: 0,
        });
      },
      flushSpeaker: () => this.session.flushSpeaker(),
      onError: (message) => this.patch({ error: message }),
      onRecordingChunk: (chunk) => this.onRecordingChunk(chunk),
      onLocalRecordingEnded: () => this.onLocalRecordingEnded(),
    });
    this.media.setAudioConfig(this.state.audioConfig);
    this.media.setPlaybackVolume(this.state.playVolume);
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
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): MediaSnapshot => this.state;

  get address(): string {
    return this.session.getEntry().address;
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
      flashFeedback(this.address, 'media.previewUnavailable', 'error');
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
        flashFeedback(this.address, 'media.cameraRecordingSaved', 'ok');
      };
      recorder.start();
      this.recorder = recorder;
      this.patch({ cameraRecording: true });
      flashFeedback(this.address, 'media.cameraRecordingStarted', 'info');
      return true;
    } catch {
      flashFeedback(this.address, 'media.previewUnavailable', 'error');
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
      this.media.startCameraFrames(Number(this.state.fps));
      this.patch({ remote: true });
      this.applyVideoLane();
    } catch (problem) {
      this.fail(problem);
    }
  }

  setFps(next: string): void {
    if (next === this.state.fps) {
      return;
    }
    this.patch({ fps: next });
    if (this.state.remote && this.connected) {
      this.media.startCameraFrames(Number(next));
    }
    if (this.state.deviceVideo || this.state.remote) {
      this.applyVideoLane();
    }
  }

  private applyVideoLane(): void {
    if (this.disposed) {
      return;
    }
    if (this.state.deviceVideo || this.state.remote) {
      this.videoOpen = true;
      this.session.openVideo({
        video: this.state.deviceVideo,
        remote: this.state.remote,
        fps: Number(this.state.fps),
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

  chooseFile(file: File | null): void {
    if (!file) {
      return;
    }
    this.media.stopFile();
    const token = ++this.fileToken;
    this.patch({
      file,
      fileName: file.name,
      fileEnvelope: [],
      filePlaying: false,
      filePosition: 0,
      fileElapsed: 0,
      fileTotal: 0,
      fileLevel: 0,
    });
    void this.media
      .fileWaveform(file)
      .then((values) => {
        if (!this.disposed && this.fileToken === token) {
          this.patch({ fileEnvelope: values });
        }
      })
      .catch(() => undefined);
  }

  async playFile(): Promise<void> {
    const file = this.state.file;
    if (!file) {
      return;
    }
    this.setError(null);
    try {
      this.media.startPlayback();
      await this.media.playFile(file);
      if (!this.disposed) {
        this.patch({ filePlaying: true });
      }
    } catch (problem) {
      this.fail(problem);
    }
  }

  async toggleFile(): Promise<void> {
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
    this.media.stopFile();
    this.patch({
      filePlaying: false,
      filePosition: 0,
      fileElapsed: 0,
      fileLevel: 0,
    });
  }

  /** Stops file playback and drops the chosen file when its source card is removed. */
  clearFile(): void {
    this.fileToken += 1;
    this.media.stopFile();
    this.patch({
      file: null,
      fileName: null,
      fileEnvelope: [],
      filePlaying: false,
      filePosition: 0,
      fileElapsed: 0,
      fileTotal: 0,
      fileLevel: 0,
    });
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

  downloadRecording(id: number): boolean {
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
          ? { downloadedRecording: { id: pending.id, bytes, total: size } }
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

  private onFileProgress(status: FileStatus): void {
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
  private stopAll(send: boolean): void {
    if (this.recorder && this.recorder.state !== 'inactive') {
      this.stopCameraRecording();
    }
    this.talkToken += 1;
    this.talkPending = false;
    this.media.stopMicrophone();
    this.media.stopCamera();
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
    if (send) {
      if (hadAudio) {
        this.session.sendMedia({ audio: false });
      }
      if (hadVideo) {
        this.session.closeVideo();
      }
      if (hadRecording) {
        this.session.sendAction({ op: 'recording', action: 'stop' });
      }
      if (hadPlayback) {
        this.session.sendAction({ op: 'recording', action: 'stopPlay' });
      }
    }
    this.patch({
      listening: false,
      talking: false,
      deviceVideo: false,
      remote: false,
      cameraRecording: false,
      filePlaying: false,
      filePosition: 0,
      fileElapsed: 0,
      fileLevel: 0,
      deviceRecording: false,
      recordingPlayback: null,
      localRecordingPlayback: null,
      recordingDownload: null,
      downloadedRecording: null,
    });
  }

  /** Stops every task explicitly, releases open device lanes and turns the lights off. */
  stopAllTasks(): void {
    if (this.disposed) {
      return;
    }
    this.stopAll(true);
    const state = this.session.getSnapshot().state;
    if (!state) {
      return;
    }
    for (const action of lightActions(state, false)) {
      this.session.sendAction(action);
    }
  }

  stopTask(task: MediaTask): void {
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

/** Saves a completed device-recording download and clears it from the resident snapshot. */
export function consumeDownloadedRecording(
  controller: MediaController,
  scope: string,
): void {
  const done = controller.getSnapshot().downloadedRecording;
  if (!done) {
    return;
  }
  try {
    const blob = new Blob([done.bytes.slice().buffer], {
      type: 'application/octet-stream',
    });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `vanling-recording-${done.id}.vlr`;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  } catch {
    // Automatic downloads may be blocked; the state still clears and the inline status reports it.
  }
  flashFeedback(scope, 'media.recordingDownloaded', 'ok');
  controller.clearDownloadedRecording();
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
