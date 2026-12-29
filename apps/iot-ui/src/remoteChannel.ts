import { useCallback, useEffect, useRef, useState } from 'react';
import type { DeviceEntry } from './devices';
import {
  FrameKind,
  decodeCapabilityPayload,
  decodeFrame,
  encodeAck,
  encodeButton,
  encodeCaps,
  encodeClientDetach,
  encodeHello,
  encodePointer,
  parseServerMessage,
  remoteWsEndpoint,
  toBytes,
  type ButtonPhase,
  type Generations,
  type Header,
  type MirrorConfig,
  type PointerPhase,
  type Ready,
  type RemoteButton,
  type RemoteForm,
} from './remoteProtocol';

export type RemoteStatus = 'connecting' | 'live' | 'error' | 'detached' | 'closed';

type PayloadFrameType = 'baseline' | 'patch' | 'keyframe' | 'raw' | 'resource';

const PAYLOAD_FRAME_TYPES: Partial<Record<number, PayloadFrameType>> = {
  [FrameKind.Baseline]: 'baseline',
  [FrameKind.Patch]: 'patch',
  [FrameKind.Keyframe]: 'keyframe',
  [FrameKind.PatchRaw]: 'raw',
  [FrameKind.Resource]: 'resource',
};

export type RealtimeFrame =
  | {
      type: PayloadFrameType;
      seq: number;
      header: Header;
      payload: Uint8Array;
    }
  | { type: 'capability'; seq: number; header: Header; caps: number }
  | { type: 'other'; seq: number; header: Header; payload: Uint8Array };

export interface RemoteChannelOptions {
  form: RemoteForm;
  entry: DeviceEntry;
  screenId?: number;
  capabilities: number;
  /** Desired mirror encoder configuration; sent in the next hello on reconnect. */
  mirrorConfig?: MirrorConfig;
  onFrame?: (frame: RealtimeFrame) => void | Promise<void>;
  onReady?: (ready: Ready) => void;
}

export interface RemoteChannel {
  status: RemoteStatus;
  error: string | null;
  generations: Generations | null;
  caps: number;
  session: number | null;
  buttons: RemoteButton[];
  mirrorConfig: MirrorConfig | null;
  reconnect: () => void;
  detach: () => void;
  sendPointer: (x: number, y: number, phase: PointerPhase, id?: number) => boolean;
  sendButton: (id: number, phase: ButtonPhase) => boolean;
  sendCaps: (caps: number) => boolean;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function sameGenerations(left: Generations, right: Generations): boolean {
  return (
    left.screen_id === right.screen_id &&
    left.topology_gen === right.topology_gen &&
    left.viewport_gen === right.viewport_gen &&
    left.layout_gen === right.layout_gen &&
    left.state_epoch === right.state_epoch
  );
}

const INITIAL_OPEN_DELAY_MS = 0;
const RETRY_BASE_MS = 200;
const MAX_CONNECT_RETRIES = 2;

/** One WebSocket per mounted remote view; hello authenticates the key, no SharedWorker. */
export function useRemoteChannel({
  form,
  entry,
  screenId = 0,
  capabilities,
  mirrorConfig: requestedMirrorConfig,
  onFrame,
  onReady,
}: RemoteChannelOptions): RemoteChannel {
  const [status, setStatus] = useState<RemoteStatus>('connecting');
  const [error, setError] = useState<string | null>(null);
  const [generations, setGenerations] = useState<Generations | null>(null);
  const [caps, setCaps] = useState(0);
  const [session, setSession] = useState<number | null>(null);
  const [buttons, setButtons] = useState<RemoteButton[]>([]);
  const [mirrorConfig, setMirrorConfig] = useState<MirrorConfig | null>(null);
  const [attempt, setAttempt] = useState(0);
  const socketRef = useRef<WebSocket | null>(null);
  const detachedRef = useRef(false);
  const generationsRef = useRef<Generations | null>(null);
  const pointerSeqRef = useRef(0);
  const onFrameRef = useRef(onFrame);
  onFrameRef.current = onFrame;
  const onReadyRef = useRef(onReady);
  onReadyRef.current = onReady;
  const requestedMirrorConfigRef = useRef(requestedMirrorConfig);
  requestedMirrorConfigRef.current = requestedMirrorConfig;
  const addressKey = entry.addresses.join('|');
  const address = entry.addresses[0] ?? (typeof window === 'undefined' ? '' : window.location.origin);

  const updateGenerations = useCallback((next: Generations | null) => {
    const previous = generationsRef.current;
    const same =
      previous === next ||
      (previous !== null &&
        next !== null &&
        sameGenerations(previous, next));
    generationsRef.current = next;
    if (!same) {
      setGenerations(next);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    let errored = false;
    let reported = false;
    let terminal = false;
    let live = false;
    let retries = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let socket: WebSocket | null = null;
    let queue: Promise<void> = Promise.resolve();
    pointerSeqRef.current = 0;
    socketRef.current = null;
    detachedRef.current = false;
    updateGenerations(null);
    setStatus('connecting');
    setError(null);
    setCaps(0);
    setSession(null);
    setButtons([]);
    setMirrorConfig(null);

    const sendJson = (ws: WebSocket, message: string) => {
      if (ws.readyState !== 1) {
        return;
      }
      try {
        ws.send(message);
      } catch {
        // The close handler reports a lost connection.
      }
    };

    const handleText = (text: string, ws: WebSocket) => {
      const message = parseServerMessage(text);
      if (!message) {
        reported = true;
        setError('bad-message');
        return;
      }
      switch (message.t) {
        case 'ready':
          live = true;
          errored = false;
          reported = false;
          setError(null);
          updateGenerations(message.generations);
          setCaps(message.capabilities);
          setSession(message.session);
          setButtons(message.buttons);
          setMirrorConfig(message.mirror ?? null);
          setStatus('live');
          onReadyRef.current?.(message);
          break;
        case 'ack':
          break;
        case 'err':
          if (message.code === 'stale') {
            // A page change advances the device generations between a press and its lift.
            // Resynchronise and drop the old contact; stale input is a silent resync, not a
            // connection failure.
            updateGenerations(message.generations);
            break;
          }
          terminal = true;
          errored = true;
          reported = true;
          setError(message.code);
          setStatus('error');
          break;
        case 'detach':
          terminal = true;
          errored = true;
          reported = true;
          updateGenerations(null);
          setError(message.reason || 'detached');
          setStatus('detached');
          try {
            ws.close();
          } catch {
            // Already closed.
          }
          break;
        case 'caps':
          setCaps(message.caps);
          break;
        case 'config':
          setMirrorConfig({ quality: message.quality, max_fps: message.max_fps });
          break;
      }
    };

    const handleBinary = async (bytes: Uint8Array, ws: WebSocket) => {
      const decoded = decodeFrame(bytes);
      if (!decoded) {
        reported = true;
        setError('bad-frame');
        return;
      }
      const { header, payload } = decoded;
      updateGenerations(header.generations);
      let frame: RealtimeFrame;
      const payloadType = PAYLOAD_FRAME_TYPES[header.kind];
      if (payloadType) {
        frame = { type: payloadType, seq: header.seq, header, payload };
      } else if (header.kind === FrameKind.Capability) {
        const nextCaps = decodeCapabilityPayload(payload);
        if (nextCaps === null) {
          reported = true;
          setError('bad-frame');
          return;
        }
        setCaps(nextCaps);
        frame = { type: 'capability', seq: header.seq, header, caps: nextCaps };
      } else {
        frame = { type: 'other', seq: header.seq, header, payload };
      }
      try {
        await onFrameRef.current?.(frame);
      } catch {
        // A renderer failure must not break the channel ACK flow.
      }
      if (payloadType) {
        sendJson(ws, encodeAck(header.seq, header.generations));
      }
    };

    const schedule = (run: () => void, delay: number) => {
      if (timer !== undefined) {
        clearTimeout(timer);
      }
      timer = setTimeout(() => {
        timer = undefined;
        if (!cancelled) {
          run();
        }
      }, delay);
    };

    const startAttempt = () => {
      errored = false;
      reported = false;
      setStatus('connecting');
      setError(null);
      connect();
    };

    const connect = () => {
      try {
        const ws = new WebSocket(remoteWsEndpoint(address, form));
        socket = ws;
        socketRef.current = ws;
        ws.binaryType = 'arraybuffer';
        ws.onopen = () => {
          if (cancelled) {
            try {
              ws.close();
            } catch {
              // Already closed.
            }
            return;
          }
          ws.send(
            encodeHello({
              screen_id: screenId,
              key: entry.key,
              capabilities,
              mirror: form === 'mirror' ? requestedMirrorConfigRef.current : undefined,
            }),
          );
        };
        ws.onmessage = (event: MessageEvent) => {
          const data: unknown = event.data;
          queue = queue
            .then(async () => {
              if (cancelled) {
                return;
              }
              if (typeof data === 'string') {
                handleText(data, ws);
                return;
              }
              let bytes: Uint8Array | null = null;
              if (data instanceof ArrayBuffer || ArrayBuffer.isView(data)) {
                bytes = toBytes(data);
              } else if (typeof Blob !== 'undefined' && data instanceof Blob) {
                bytes = new Uint8Array(await data.arrayBuffer());
              }
              if (bytes) {
                await handleBinary(bytes, ws);
              }
            })
            .catch(() => {
              if (!cancelled) {
                reported = true;
                setError('bad-frame');
              }
            });
        };
        ws.onerror = () => {
          if (cancelled || detachedRef.current) {
            return;
          }
          errored = true;
          if (!reported) {
            reported = true;
            setError('connection-error');
          }
        };
        ws.onclose = () => {
          if (cancelled) {
            return;
          }
          if (socketRef.current === ws) {
            socketRef.current = null;
          }
          if (!live && !terminal && !detachedRef.current) {
            errored = true;
            if (!reported) {
              reported = true;
              setError('connection-error');
            }
            if (retries < MAX_CONNECT_RETRIES) {
              retries += 1;
              schedule(startAttempt, RETRY_BASE_MS * 2 ** (retries - 1));
              return;
            }
          }
          setStatus((previous) => {
            if (previous === 'detached') {
              return previous;
            }
            return errored ? 'error' : 'closed';
          });
        };
      } catch (err) {
        if (!cancelled) {
          terminal = true;
          errored = true;
          reported = true;
          setError(errorText(err));
          setStatus('error');
        }
      }
    };
    // StrictMode runs setup -> cleanup -> setup synchronously; deferring the socket lets the
    // first cleanup cancel it so the surviving mount opens the only connection.
    schedule(startAttempt, INITIAL_OPEN_DELAY_MS);

    return () => {
      cancelled = true;
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      queue = Promise.resolve();
      const ws = socket;
      socket = null;
      if (socketRef.current === ws) {
        socketRef.current = null;
      }
      if (ws && ws.readyState <= 1) {
        try {
          ws.close();
        } catch {
          // Already closed.
        }
      }
    };
  }, [form, entry.id, entry.key, addressKey, address, screenId, capabilities, attempt, updateGenerations]);

  const send = useCallback((message: string) => {
    const ws = socketRef.current;
    if (!ws || ws.readyState !== 1) {
      return false;
    }
    try {
      ws.send(message);
      return true;
    } catch {
      return false;
    }
  }, []);

  const nextSeq = useCallback(() => {
    pointerSeqRef.current = (pointerSeqRef.current + 1) >>> 0;
    if (pointerSeqRef.current === 0) {
      pointerSeqRef.current = 1;
    }
    return pointerSeqRef.current;
  }, []);

  const sendPointer = useCallback(
    (x: number, y: number, phase: PointerPhase, id = 0) => {
      const current = generationsRef.current;
      if (!current) {
        return false;
      }
      return send(
        encodePointer({
          id: id & 0xff,
          seq: nextSeq(),
          x,
          y,
          phase,
          generations: current,
        }),
      );
    },
    [send, nextSeq],
  );

  const sendButton = useCallback(
    (id: number, phase: ButtonPhase) => {
      const current = generationsRef.current;
      if (!current) {
        return false;
      }
      return send(
        encodeButton({
          id: id & 0xff,
          seq: nextSeq(),
          phase,
          generations: current,
        }),
      );
    },
    [send, nextSeq],
  );

  const sendCaps = useCallback((next: number) => send(encodeCaps(next)), [send]);

  const detach = useCallback(() => {
    detachedRef.current = true;
    const ws = socketRef.current;
    if (ws && ws.readyState === 1) {
      try {
        ws.send(encodeClientDetach());
      } catch {
        // Closing below still releases the view.
      }
    }
    setStatus('detached');
    if (ws) {
      try {
        ws.close();
      } catch {
        // Already closed.
      }
    }
  }, []);

  const reconnect = useCallback(() => {
    setAttempt((value) => value + 1);
  }, []);

  return {
    status,
    error,
    generations,
    caps,
    session,
    buttons,
    mirrorConfig,
    reconnect,
    detach,
    sendPointer,
    sendButton,
    sendCaps,
  };
}
