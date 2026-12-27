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
  encodeFocus,
  encodeHello,
  encodeIme,
  encodePointer,
  encodeSemanticOp,
  parseServerMessage,
  remoteWsEndpoint,
  type ButtonPhase,
  type Generations,
  type Header,
  type MirrorConfig,
  type PointerPhase,
  type Ready,
  type RemoteButton,
  type SemanticOpAction,
  type RemoteForm,
} from './remoteProtocol';

export type RemoteStatus = 'connecting' | 'live' | 'error' | 'detached' | 'closed';

export type RealtimeFrame =
  | {
      type: 'baseline' | 'patch' | 'keyframe' | 'raw' | 'resource';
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
  sendFocus: (tag: number) => boolean;
  sendIme: (text: string) => boolean;
  sendSemanticOp: (tag: number, action: SemanticOpAction) => boolean;
  sendCaps: (caps: number) => boolean;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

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
  const generationsRef = useRef<Generations | null>(null);
  const pointerSeqRef = useRef(0);
  const detachedRef = useRef(false);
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
        previous.screen_id === next.screen_id &&
        previous.topology_gen === next.topology_gen &&
        previous.viewport_gen === next.viewport_gen &&
        previous.layout_gen === next.layout_gen &&
        previous.state_epoch === next.state_epoch);
    generationsRef.current = next;
    if (!same) {
      setGenerations(next);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    let errored = false;
    let socket: WebSocket | null = null;
    let queue: Promise<void> = Promise.resolve();
    detachedRef.current = false;
    pointerSeqRef.current = 0;
    socketRef.current = null;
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
        setError('bad-message');
        return;
      }
      switch (message.t) {
        case 'ready':
          errored = false;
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
          errored = true;
          setError(message.code);
          setStatus('error');
          break;
        case 'detach':
          errored = true;
          detachedRef.current = true;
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
        setError('bad-frame');
        return;
      }
      const { header, payload } = decoded;
      updateGenerations(header.generations);
      let frame: RealtimeFrame;
      switch (header.kind) {
        case FrameKind.Baseline:
          frame = { type: 'baseline', seq: header.seq, header, payload };
          break;
        case FrameKind.Patch:
          frame = { type: 'patch', seq: header.seq, header, payload };
          break;
        case FrameKind.Keyframe:
          frame = { type: 'keyframe', seq: header.seq, header, payload };
          break;
        case FrameKind.PatchRaw:
          frame = { type: 'raw', seq: header.seq, header, payload };
          break;
        case FrameKind.Resource:
          frame = { type: 'resource', seq: header.seq, header, payload };
          break;
        case FrameKind.Capability: {
          const nextCaps = decodeCapabilityPayload(payload);
          if (nextCaps === null) {
            setError('bad-frame');
            return;
          }
          setCaps(nextCaps);
          frame = { type: 'capability', seq: header.seq, header, caps: nextCaps };
          break;
        }
        default:
          frame = { type: 'other', seq: header.seq, header, payload };
          break;
      }
      try {
        await onFrameRef.current?.(frame);
      } catch {
        // A renderer failure must not break the channel ACK flow.
      }
      if (
        header.kind === FrameKind.Baseline ||
        header.kind === FrameKind.Patch ||
        header.kind === FrameKind.Resource ||
        header.kind === FrameKind.Keyframe ||
        header.kind === FrameKind.PatchRaw
      ) {
        sendJson(ws, encodeAck(header.seq, header.generations));
      }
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
              if (data instanceof ArrayBuffer) {
                bytes = new Uint8Array(data);
              } else if (ArrayBuffer.isView(data)) {
                bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
              } else if (typeof Blob !== 'undefined' && data instanceof Blob) {
                bytes = new Uint8Array(await data.arrayBuffer());
              }
              if (bytes) {
                await handleBinary(bytes, ws);
              }
            })
            .catch(() => {
              if (!cancelled) {
                setError('bad-frame');
              }
            });
        };
        ws.onerror = () => {
          if (!cancelled) {
            errored = true;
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
          setStatus((previous) => {
            if (previous === 'detached') {
              return previous;
            }
            return errored ? 'error' : 'closed';
          });
        };
      } catch (err) {
        if (!cancelled) {
          setError(errorText(err));
          setStatus('error');
        }
      }
    };
    connect();

    return () => {
      cancelled = true;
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

  const sendPointer = useCallback(
    (x: number, y: number, phase: PointerPhase, id = 0) => {
      const current = generationsRef.current;
      if (!current) {
        return false;
      }
      pointerSeqRef.current = (pointerSeqRef.current + 1) >>> 0;
      if (pointerSeqRef.current === 0) {
        pointerSeqRef.current = 1;
      }
      return send(
        encodePointer({
          id: id & 0xff,
          seq: pointerSeqRef.current,
          x,
          y,
          phase,
          generations: current,
        }),
      );
    },
    [send],
  );

  const sendButton = useCallback(
    (id: number, phase: ButtonPhase) => {
      const current = generationsRef.current;
      if (!current) {
        return false;
      }
      pointerSeqRef.current = (pointerSeqRef.current + 1) >>> 0;
      if (pointerSeqRef.current === 0) {
        pointerSeqRef.current = 1;
      }
      return send(
        encodeButton({
          id: id & 0xff,
          seq: pointerSeqRef.current,
          phase,
          generations: current,
        }),
      );
    },
    [send],
  );

  const sendFocus = useCallback(
    (tag: number) => {
      const current = generationsRef.current;
      return current ? send(encodeFocus(tag, current)) : false;
    },
    [send],
  );

  const sendIme = useCallback(
    (text: string) => {
      const current = generationsRef.current;
      return current ? send(encodeIme(text, current)) : false;
    },
    [send],
  );

  const sendSemanticOp = useCallback(
    (tag: number, action: SemanticOpAction) => {
      const current = generationsRef.current;
      if (!current) {
        return false;
      }
      pointerSeqRef.current = (pointerSeqRef.current + 1) >>> 0;
      if (pointerSeqRef.current === 0) {
        pointerSeqRef.current = 1;
      }
      return send(encodeSemanticOp(tag, pointerSeqRef.current, action, current));
    },
    [send],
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
    sendFocus,
    sendIme,
    sendSemanticOp,
    sendCaps,
  };
}
