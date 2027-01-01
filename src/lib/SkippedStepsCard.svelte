<script lang="ts">
  import { onMount } from "svelte";
  import { loadSkippedSteps, setStepSkipped, type SkippedSteps, type StepInfo } from "./steps";

  interface Props {
    /** After a change, e.g. to re-detect what topgrade would run. */
    onchange?: () => void;
  }

  let { onchange }: Props = $props();

  let data = $state<SkippedSteps | null>(null);
  let loadError = $state("");
  /** Problem with the last change (e.g. the file became unreadable). */
  let actionError = $state("");
  let busy = $state<string | null>(null);
  let query = $state("");
  let showAll = $state(false);
  /** Changed here; stays listed even if the last dry run didn't find it. */
  let touched = $state<string[]>([]);

  onMount(reload);

  async function reload() {
    try {
      data = await loadSkippedSteps();
      loadError = "";
    } catch (e) {
      loadError = String(e);
    }
  }

  async function toggle(id: string, skipped: boolean) {
    busy = id;
    actionError = "";
    try {
      data = await setStepSkipped(id, skipped);
      if (!touched.includes(id)) touched = [...touched, id];
      onchange?.();
    } catch (e) {
      actionError = String(e);
      await reload();
    } finally {
      busy = null;
    }
  }

  let skipped = $derived(data?.steps.filter((s) => s.skipped) ?? []);
  let locked = $derived(!data || data.error !== null);

  function matches(step: StepInfo, q: string): boolean {
    return [step.label, step.id, ...step.names].some((t) => t.toLowerCase().includes(q));
  }

  /** Steps that can be skipped: search results, else those found here (or all). */
  let candidates = $derived.by(() => {
    const rest = data?.steps.filter((s) => !s.skipped) ?? [];
    const q = query.trim().toLowerCase();
    if (q) return rest.filter((s) => matches(s, q));
    return showAll ? rest : rest.filter((s) => s.detected || touched.includes(s.id));
  });
  let detectedCount = $derived(data?.steps.filter((s) => !s.skipped && s.detected).length ?? 0);
  let allCount = $derived(data?.steps.filter((s) => !s.skipped).length ?? 0);
</script>

<section class="card skipped">
  <h2>Skipped steps</h2>
  <p class="hint">
    Topgrade leaves these steps out of every run, from this app and from a terminal. Useful for tools that update
    themselves or always fail here.
  </p>

  {#if loadError}
    <div class="note bad">Couldn't load Topgrade's steps: {loadError}</div>
  {:else if !data}
    <p class="hint">Asking Topgrade for its steps…</p>
  {:else}
    {#if data.error}
      <div class="note bad" role="alert">
        <strong>Topgrade's config file has a problem, so the app won't change it.</strong>
        Fix it in a text editor, then <button class="link-button" onclick={reload}>check again</button>.
        <pre>{data.error}</pre>
      </div>
    {/if}
    {#if actionError}
      <div class="note bad" role="alert">{actionError}</div>
    {/if}
    {#each data.unknown as id}
      <div class="note warn">
        <span>
          <code>{id}</code> is skipped in the config, but Topgrade has no step with that name, so it won't start.
        </span>
        <button class="btn small" disabled={locked || busy !== null} onclick={() => toggle(id, false)}>Remove</button>
      </div>
    {/each}

    {#if skipped.length > 0}
      <ul class="rows" aria-label="Skipped steps">
        {#each skipped as step (step.id)}
          <li>
            <span class="name">{step.label}</span>
            <code>{step.id}</code>
            <button
              class="btn small"
              disabled={locked || busy !== null}
              onclick={() => toggle(step.id, false)}
              aria-label={`Run ${step.label} again`}
            >
              {busy === step.id ? "Saving…" : "Run again"}
            </button>
          </li>
        {/each}
      </ul>
    {:else if !data.error}
      <p class="empty">No steps are skipped; Topgrade runs everything it finds.</p>
    {/if}

    <div class="add">
      <label class="search">
        <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true"
          ><circle cx="11" cy="11" r="7" /><path d="M20 20l-4-4" /></svg
        >
        <span class="visually-hidden">Find a step to skip</span>
        <input type="search" placeholder="Find a step to skip" bind:value={query} disabled={locked} />
      </label>
      {#if !query.trim()}
        <p class="hint">
          {showAll
            ? `All ${allCount} steps Topgrade supports here.`
            : `${detectedCount} ${detectedCount === 1 ? "step" : "steps"} found on this computer.`}
          <button class="link-button" onclick={() => (showAll = !showAll)}>
            {showAll ? "Show only steps found here" : `Show all ${allCount}`}
          </button>
        </p>
      {/if}
      {#if candidates.length > 0}
        <ul class="rows candidates" aria-label="Steps that can be skipped">
          {#each candidates as step (step.id)}
            <li>
              <span class="name">{step.label}</span>
              <code>{step.id}</code>
              {#if step.detected}<span class="source-tag">found here</span>{/if}
              <button
                class="btn small"
                disabled={locked || busy !== null}
                onclick={() => toggle(step.id, true)}
                aria-label={`Skip ${step.label}`}
              >
                {busy === step.id ? "Saving…" : "Skip"}
              </button>
            </li>
          {/each}
        </ul>
      {:else if query.trim()}
        <p class="hint">Topgrade has no step matching “{query.trim()}”.</p>
      {/if}
    </div>

    <p class="hint">
      Saved in <code>{data.configPath}</code> as <code>[misc] disable</code>; comments and other settings stay as they
      are.
      {#if data.otherFiles}
        Steps skipped in Topgrade's other config files (<code>topgrade.d</code> or <code>[include]</code>) aren't listed
        here.
      {/if}
      {#if !data.fromTopgrade}
        Topgrade didn't answer, so this is the step list of Topgrade {data.tableVersion}.
      {/if}
    </p>
  {/if}
</section>

<style>
  section {
    padding: 20px 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }

  .hint {
    color: var(--muted);
    font-size: 13px;
    margin: 0;
  }

  .empty {
    margin: 0;
  }

  .note {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border-radius: 10px;
    border: 1px solid;
    font-size: 13px;
  }

  .note.bad {
    display: block;
    background: var(--danger-soft);
    border-color: var(--danger-border);
  }

  .note pre {
    margin: 8px 0 0;
    white-space: pre-wrap;
    font-family: ui-monospace, Menlo, monospace;
    font-size: 12px;
  }

  .note.warn {
    background: var(--warn-soft);
    border-color: var(--warn-border);
    color: var(--warn-text);
  }

  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border-soft);
    border-radius: 10px;
  }

  .candidates {
    max-height: 320px;
    overflow-y: auto;
  }

  .rows li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px 6px 14px;
    min-height: 36px;
  }

  .rows li + li {
    border-top: 1px solid var(--border-soft);
  }

  .name {
    font-weight: 500;
  }

  code {
    font-family: ui-monospace, Menlo, monospace;
    font-size: 12px;
    color: var(--muted);
  }

  .rows .btn {
    margin-left: auto;
  }

  .btn.small {
    min-height: 28px;
    padding: 0 12px;
    font-size: 13px;
  }

  .add {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 320px;
    min-height: 36px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--muted);
  }

  .search svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    flex-shrink: 0;
  }

  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    outline: 0;
    background: none;
    color: var(--text);
    font: inherit;
  }

  .search:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
