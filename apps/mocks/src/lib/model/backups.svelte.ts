/** A backup's pane in Settings: which backup it shows (the menu can ask for one), and settings only the design has. */
export const backupsView = $state<{
  selected: string | null;
  /** The removal alert is up. */
  removing: boolean;
  /** Future: each backup on its own schedule. */
  schedule: Record<string, 'continuous' | 'daily' | 'manual'>;
  /** Future: pause one backup while the others carry on. */
  paused: Record<string, boolean>;
}>({ selected: null, removing: false, schedule: {}, paused: {} });
