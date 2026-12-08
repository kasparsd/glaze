import type { DestinationKind } from '../../model/types';

/** The destination steps of setup, in order. Platform steps (permissions, what to back up) come after. */
export type SetupStep = 'destination' | 'connect' | 'signin' | 'name';

export const setupSteps: { id: SetupStep; label: string }[] = [
  { id: 'destination', label: 'Destination' },
  { id: 'connect', label: 'Connect' },
  { id: 'signin', label: 'Sign in' },
  { id: 'name', label: 'Name' },
];

/** Steps that apply to a destination: only your own server has a Connect step. */
export function stepsFor(kind: DestinationKind) {
  return setupSteps.filter((s) => s.id !== 'connect' || kind === 'glaze');
}

/** What the flow hands back when the computer is named. */
export interface SetupResult {
  destination: DestinationKind;
  email: string;
  computerName: string;
  /** Continue an existing backup instead of starting a new one. */
  adopt: boolean;
}
