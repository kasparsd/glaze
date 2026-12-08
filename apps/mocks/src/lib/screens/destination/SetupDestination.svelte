<script lang="ts" module>
  export { setupSteps, stepsFor } from './steps';
  export type { SetupStep, SetupResult } from './steps';
</script>

<script lang="ts">
  /**
   * The destination part of setup as one flow: choice → connect (own server
   * only) → sign in → name this computer. Platform setup shells embed it and
   * draw their own chrome and progress from `step`/`onstep` and `stepsFor`.
   * Platform steps (permissions, what to back up) follow `oncomplete`.
   */
  import { store } from '../../model/store.svelte';
  import type { DestinationKind, ServerInfo } from '../../model/types';
  import SignIn from '../settings/SignIn.svelte';
  import ConnectServer from './ConnectServer.svelte';
  import DestinationChoice from './DestinationChoice.svelte';
  import NameComputer from './NameComputer.svelte';
  import type { SetupResult, SetupStep } from './steps';

  let { step = $bindable<SetupStep>('destination'), onstep, oncomplete, server }: {
    /** Current step. Bindable, so a shell can also read or set it. */
    step?: SetupStep;
    onstep?: (s: SetupStep) => void;
    /** The computer is named. The store is signed in; platform steps come next. */
    oncomplete?: (r: SetupResult) => void;
    /** A setup link's server address (`glaze://connect?server=…`): starts at Connect with it filled in. */
    server?: string;
  } = $props();

  // A setup link skips the choice. Backblaze stays the preselected choice otherwise.
  // svelte-ignore state_referenced_locally
  let kind = $state<DestinationKind>(server ? 'glaze' : 'backblaze');
  let email = $state('');
  // svelte-ignore state_referenced_locally
  if (server && step === 'destination') step = 'connect';

  function go(s: SetupStep) {
    step = s;
    onstep?.(s);
  }

  function chosen(k: DestinationKind) {
    kind = k;
    if (k === 'backblaze') {
      store.setDestination('backblaze');
      go('signin');
    } else go('connect');
  }

  function connected(info: ServerInfo) {
    store.setDestination('glaze', { url: info.url, name: info.name, version: info.version, fingerprint: info.fingerprint });
    go('signin');
  }

  function named(r: { name: string; adopt: boolean }) {
    store.signIn(email || undefined);
    store.computerName = r.name;
    oncomplete?.({ destination: kind, email: email || store.account.email, computerName: r.name, adopt: r.adopt });
  }
</script>

{#if step === 'destination'}
  <DestinationChoice bind:value={kind} oncontinue={chosen} />
{:else if step === 'connect'}
  <ConnectServer address={server} onconnected={connected} onback={() => go('destination')} />
{:else if step === 'signin'}
  <SignIn ondestination={() => go('destination')} onsignedin={(e) => { email = e; go('name'); }} />
{:else}
  <NameComputer oncontinue={named} />
{/if}
