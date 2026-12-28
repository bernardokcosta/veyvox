import type { Admission } from './transport';
import type { NoAdmission, People } from './session';

/** What the page tells the worker. */
export type ToWorker =
  | { type: 'start'; origin: string; people: People; port: MessagePort }
  /** The game asked for the channel again. */
  | { type: 'repeat' }
  | { type: 'admission'; admission: Admission | NoAdmission }
  | { type: 'people'; people: People }
  | { type: 'signal'; to: string; signal: unknown }
  | { type: 'close' };

/** What the worker tells the page. Everything for the game goes through the port. */
export type FromWorker =
  | { type: 'admit' }
  | { type: 'signal'; from: string; signal: unknown };
