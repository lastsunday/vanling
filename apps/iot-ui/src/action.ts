import type { Action } from './schemas';

/** Sends one device verb over the active session; pages never care whether a tab is leader. */
export type ActionSender = (action: Action) => boolean | void | Promise<boolean | void>;
