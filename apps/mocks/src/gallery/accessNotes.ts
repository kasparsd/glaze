import type { AccessOption } from '../lib/model/access.svelte';

/** Side notes for the Full Disk Access lab. Sources: docs/notes/2026-12-12-full-disk-access-onboarding.md. */
export const accessFindings: Record<AccessOption, { tryIt: string[]; pros: string[]; cons: string[]; seenIn: string[] }> = {
  link: {
    tryIt: [
      'Before 27.3: Open System Settings lands on the list. Click +, choose Glaze, authenticate, then Check Again.',
      'Switch to 27.3: the same button stops at Privacy & Security, and the sentence no longer matches what is on screen.',
    ],
    pros: [
      'Only system UI; nothing to redraw when System Settings changes.',
    ],
    cons: [
      'One sentence to remember while working in another app.',
      'No detection: the person has to come back and say they’re done.',
      'On 27.3 the deep link no longer opens Full Disk Access (Apple DTS: plan on it), and the sentence says nothing about Bypass System Protections.',
    ],
    seenIn: ['Glaze before the Full Disk Access page (menu: Open Privacy Settings…).', 'Backblaze: written steps for both Backblaze and bzbmenu, then restart the Mac.', 'Arq 7: add Arq.app with +.'],
  },
  steps: {
    tryIt: [
      'Tick “Glaze already in the list” (before 27.3) for the easy case: one switch.',
      'Open System Settings and follow the steps; Glaze notices the grant and the first step ticks itself.',
    ],
    pros: [
      'The person knows what to look for before leaving; the steps are written for this Mac’s macOS.',
      'Detection removes the “come back and click” step.',
      'No windows other than Glaze’s; the picture is informational and shows the list, not a system alert.',
    ],
    cons: [
      'The picture and steps go stale when Apple changes System Settings; they need an OS-version switch.',
      'Doesn’t prepare the person for 27.3’s Choose Folders default.',
    ],
    seenIn: ['SuperDuper on 27.3: replaced its drag overlay with steps that follow where the person is.'],
  },
  drag: {
    tryIt: [
      'Before 27.3: Open System Settings; drag Glaze from the small panel into the list.',
      'Switch to 27.3: the list refuses the drop, and the panel has to be dismissed.',
    ],
    pros: [
      'Before 27.3 it removed the hardest step: finding the app in an open panel.',
    ],
    cons: [
      'Reported gone in 27.3: “you can’t even drag and drop the application into the list” (SuperDuper’s developer).',
      'Follows another app’s window, which needs Accessibility or window-server data, and is custom UI next to system UI (AGENTS.md rules 2 and 6).',
      'Drag has no keyboard or VoiceOver path; + must be spelled out anyway.',
    ],
    seenIn: ['Carbon Copy Cloner (drag the icon; dragging opens Settings).', 'SuperDuper (until 27.3).', 'PermissionFlow (MIT, Swift package).'],
  },
  guided: {
    tryIt: [
      '27.3: follow the steps; choose Choose Folders… to see the partial state, then try again with Bypass System Protections.',
      'Before 27.3: one switch, or + if Glaze isn’t listed.',
      'Not Now carries on with everything else; the menu bar keeps the Full Disk Access state and reopens this page.',
    ],
    pros: [
      'Asks at the moment of need (takeover, or folders that include protected places) and says exactly what can’t be read.',
      'Explains the 27.3 choice before the person meets it, and treats a folders-only grant as its own state.',
      'Detection plus a daemon restart: “Later” on the quit prompt is fine. Never blocks the backup.',
      'System components only; no drag panel.',
    ],
    cons: [
      'Steps per OS version to keep up to date.',
      'Which process needs the grant (Glaze.app or bzclient) must be checked on a clean Mac (roadmap M3).',
      'The real fix on 27.3 is Apple’s backup entitlement; its details aren’t published yet.',
    ],
    seenIn: [],
  },
};
