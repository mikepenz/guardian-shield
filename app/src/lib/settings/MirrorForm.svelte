<script lang="ts">
  // The mirror of one registry. What is typed here, secrets too, is gone once the form closes.
  import { tick, untrack } from 'svelte';
  import type { Login, Mirror } from '../api';
  import Seg from '../Seg.svelte';
  import { act, app } from '../state.svelte';
  import { addressProblem, example, secretName, server } from './mirror';

  let { mirror, saved, cancel }: { mirror: Mirror; saved: (warning: string | null) => void; cancel: () => void } = $props();
  const uid = $props.id();
  const KINDS: [Mirror['login'], string][] = [['none', 'None'], ['token', 'Token'], ['password', 'User name and password']];
  let url = $state(untrack(() => mirror.url ?? '')), kind = $state(untrack(() => mirror.login)), user = $state(untrack(() => mirror.user));
  let token = $state(''), password = $state(''), wantKeep = $state(true);
  let tried = $state(false), busy = $state(false);
  let form: HTMLFormElement | undefined = $state();

  const address = $derived(url.trim());
  /** There is a saved token or password of the chosen kind. */
  const has = $derived(!!mirror.url && kind !== 'none' && kind === mirror.login);
  const moved = $derived(has && !!server(address) && server(address) !== server(mirror.url!));
  const renamed = $derived(has && kind === 'password' && user.trim() !== mirror.user);
  const canKeep = $derived(has && !mirror.error && !moved && !renamed);
  const keeping = $derived(canKeep && wantKeep);
  const why = $derived(!has ? '' : mirror.error ? `The saved ${secretName(kind)} can’t be used, so enter it again.`
    : moved ? `The saved ${secretName(kind)} is only for the old server, so enter it again.`
    : renamed ? 'A new user name needs its password.' : '');
  const wrong = $derived({
    url: addressProblem(address),
    user: kind !== 'password' ? '' : !user.trim() ? 'Enter the user name.' : user.includes(':') ? 'A user name can’t contain a colon.' : '',
    token: kind === 'token' && !keeping && !token.trim() ? 'Enter the token.' : '',
    password: kind === 'password' && !keeping && !password ? 'Enter the password.' : '',
  });
  const login = (): Login => keeping ? { kind: 'keep' }
    : kind === 'token' ? { kind, token: token.trim() } : kind === 'password' ? { kind, user: user.trim(), password } : { kind };

  async function send(done: string, to: string | null, how: Login) {
    if (busy) return;
    busy = true;
    let warning: string | null = null;
    const ok = await act<{ warning: string | null }>(done, 'set-mirror', { registry: mirror.registry, url: to, login: how }, (a) => (warning = a.warning));
    busy = false;
    if (ok) saved(warning);
  }
  async function save(e: SubmitEvent) {
    e.preventDefault();
    tried = true;
    if (Object.values(wrong).some(Boolean)) {
      await tick();
      return form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    }
    await send('Mirror saved', address, login());
  }
  const remove = () => (app.sheet = {
    title: `Use the public registry for ${mirror.name}?`, bad: true, button: 'Use the public registry',
    text: `A private package could then be replaced by a public one with the same name, which anyone may have published.${mirror.login === 'none' ? '' : ` The saved ${secretName(mirror.login)} is deleted.`}`,
    done: () => send(`${mirror.name} comes from the public registry again`, null, { kind: 'none' }),
  });
  const first = (input: HTMLInputElement) => { input.focus({ preventScroll: true }); queueMicrotask(() => input.form?.scrollIntoView({ block: 'nearest' })); };
</script>

{#snippet problem(of: keyof typeof wrong)}
  {#if tried && wrong[of]}<small class="bad" id="{uid}-{of}" role="alert">{wrong[of]}</small>{/if}
{/snippet}
{#snippet secret(of: 'token' | 'password', label: string)}
  <label><span>{label}</span><input type="password" autocomplete="off" autocapitalize="off" spellcheck="false" aria-invalid={tried && !!wrong[of]} aria-describedby="{uid}-{of}"
    bind:value={() => (of === 'token' ? token : password), (v) => (of === 'token' ? (token = v) : (password = v))} />{@render problem(of)}</label>
{/snippet}

<!-- Escape from any of its fields closes it. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form bind:this={form} id="{uid}-form" aria-label="Mirror for {mirror.name}" novalidate onsubmit={save} onkeydown={(e) => { if (e.key === 'Escape' && !busy) { e.preventDefault(); cancel(); } }}>
  <label><span>Address of the mirror</span><input type="text" inputmode="url" placeholder={example(mirror.ecosystem)} autocomplete="off" autocapitalize="off" spellcheck="false"
    aria-invalid={tried && !!wrong.url} aria-describedby="{uid}-url" bind:value={url} use:first />{@render problem('url')}</label>
  <div class="field"><span>Sign-in</span><Seg label="Sign-in" value={kind} options={KINDS} pick={(k) => (kind = k)} /></div>
  {#if kind === 'password'}
    <label><span>User name</span><input type="text" autocomplete="off" autocapitalize="off" spellcheck="false" aria-invalid={tried && !!wrong.user} aria-describedby="{uid}-user" bind:value={user} />{@render problem('user')}</label>
  {/if}
  {#if why}<p role="status">{why}</p>{/if}
  {#if canKeep}<label class="keep"><input type="checkbox" bind:checked={wantKeep} />Keep the saved {secretName(kind)}</label>{/if}
  {#if kind === 'token' && !keeping}{@render secret('token', canKeep ? 'New token' : 'Token')}{/if}
  {#if kind === 'password' && !keeping}{@render secret('password', canKeep ? 'New password' : 'Password')}{/if}
  {#if kind !== 'none'}<p>The {secretName(kind)} is kept in the keychain of macOS, where only the background service can read it.</p>{/if}
  <div class="acts">
    <button class="btn sm primary" aria-disabled={busy}>{busy ? 'Saving…' : 'Save'}</button>
    <button type="button" class="btn sm ghost" aria-disabled={busy} onclick={() => busy || cancel()}>Cancel</button>
    {#if mirror.url}<button type="button" class="btn sm public" aria-disabled={busy} onclick={() => busy || remove()}>Use the public registry…</button>{/if}
  </div>
</form>

<style>
  form { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; padding: 13px 16px 14px; border-top: 1px solid var(--line); background: var(--subtle); }
  :global(html[data-dark]) form { background: var(--hover); }
  label, .field { display: grid; justify-items: start; gap: 5px; max-width: 480px; }
  span { font-weight: 500; font-size: 13px; }
  input:not([type="checkbox"]) { width: 100%; height: 32px; padding: 0 10px; border: 1px solid var(--line-2); border-radius: 8px; background: var(--surface); }
  input[aria-invalid="true"] { border-color: var(--bad); }
  .keep { display: flex; align-items: center; gap: 9px; cursor: pointer; }
  .keep input { width: 14px; height: 14px; margin: 0; accent-color: var(--accent); }
  p, small { color: var(--text-2); font-size: 12.5px; }
  .bad { color: var(--bad); }
  .field :global(.seg) { max-width: 100%; background: var(--press); }
  :global(html[data-dark]) .field :global(.seg) { background: var(--surface); }
  .acts { margin-top: 2px; }
  .public { margin-left: auto; }
  [aria-disabled="true"] { opacity: .5; cursor: default; }
</style>
