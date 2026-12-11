/** The Backups tab in Settings: which backup it shows (the menu can ask for one), and settings only the design has. */
export const backupsView = $state<{
  selected: string | null;
  tab: 'destination' | 'folders' | 'exclusions';
  /** Future: each backup on its own schedule. */
  schedule: Record<string, 'continuous' | 'daily' | 'manual'>;
  /** Future: pause one backup while the others carry on. */
  paused: Record<string, boolean>;
}>({ selected: null, tab: 'destination', schedule: {}, paused: {} });
