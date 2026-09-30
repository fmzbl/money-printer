export type Backtest = { rows: number; bets: number; wins: number; win_rate_pct: number; net_pnl: number; fees: number; final_wallet: number; max_drawdown_pct: number };
export type Health = { ok: boolean; phase: string; live_enabled: boolean; model_sha256: string; data_sha256: string; last_job: string | null; evidence: string };
export type Status = { model_version: string; feature_count: number; mode: string; paused: boolean; live_enabled: boolean; health: Health; backtest: Backtest };

export function formatMoney(value: number): string { return new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 }).format(value); }
export function safetyLabel(status: Pick<Status, "mode" | "paused" | "live_enabled">): string {
  if (status.live_enabled) return "LIVE CONNECTOR ENABLED";
  if (status.paused) return "PAUSED · no orders";
  return `${status.mode.toUpperCase()} · no live orders`;
}

export class AdminPanel {
  private root: HTMLElement;
  private apiBase: string;
  constructor(root: HTMLElement, apiBase = "http://127.0.0.1:8080/api") { this.root = root; this.apiBase = apiBase; }

  async refresh(): Promise<void> {
    const [status, config, audit] = await Promise.all([
      fetch(`${this.apiBase}/status`).then(r => r.json()) as Promise<Status>,
      fetch(`${this.apiBase}/config`).then(r => r.json()) as Promise<Record<string, unknown>>,
      fetch(`${this.apiBase}/audit`).then(r => r.json()) as Promise<Array<{ at: number; event: string }>>,
    ]);
    this.render(status, config, audit);
  }

  async control(action: "pause" | "resume" | "dry-run" | "shadow"): Promise<void> {
    await fetch(`${this.apiBase}/control/${action}`, { method: "POST" });
    await this.refresh();
  }

  render(status: Status, config: Record<string, unknown>, audit: Array<{ at: number; event: string }>): void {
    const b = status.backtest;
    const evidence = status.health.ok ? `evidence complete · model ${status.health.model_sha256} · data ${status.health.data_sha256}` : `evidence incomplete · ${status.health.evidence}`;
    this.root.innerHTML = `<main class="shell">
      <header><div><p class="eyebrow">MONEY-PRINTER / ADMIN</p><h1>Model operations</h1></div><span class="safety">${safetyLabel(status)}</span></header>
      <section class="grid">
        <article><span>Model</span><strong>${status.model_version}</strong><small>${status.feature_count} features · ${evidence}</small></article>
        <article><span>Wallet basis</span><strong>${formatMoney(Number(config.wallet ?? 100))}</strong><small>dry-run accounting only</small></article>
        <article><span>OOS win rate</span><strong>${b.win_rate_pct.toFixed(2)}%</strong><small>${b.bets.toLocaleString()} bets / ${b.rows.toLocaleString()} rows</small></article>
        <article><span>Net PnL</span><strong>${formatMoney(b.net_pnl)}</strong><small>${formatMoney(b.fees)} fees · ${b.max_drawdown_pct.toFixed(2)}% drawdown</small></article>
      </section>
      <section class="panel"><div class="panel-title"><h2>Controls</h2><span>Live trading is hard-disabled</span></div>
        <div class="actions"><button data-action="pause">Pause</button><button data-action="resume">Resume</button><button data-action="dry-run">Dry run</button><button data-action="shadow">Shadow</button></div>
        <p class="note">Mode: <b>${status.mode}</b> · ${status.paused ? "paused" : "running"}. Orders, positions and balances are not connected to an exchange.</p>
      </section>
      <section class="split"><article class="panel"><div class="panel-title"><h2>Backtest report</h2><span>2026-04-04 → 2026-09-20</span></div><dl><dt>Final wallet</dt><dd>${formatMoney(b.final_wallet)}</dd><dt>Winning bets</dt><dd>${b.wins.toLocaleString()}</dd><dt>Spread + gas</dt><dd>${formatMoney(b.fees)}</dd><dt>Slippage</dt><dd>$0.02 adverse fill</dd></dl></article>
      <article class="panel"><div class="panel-title"><h2>Audit history</h2><span>${audit.length} events</span></div><ul class="audit">${audit.slice().reverse().map(x => `<li><time>${new Date(x.at * 1000).toISOString()}</time>${x.event}</li>`).join("")}</ul></article></section>
    </main>`;
    this.root.querySelectorAll<HTMLButtonElement>("button[data-action]").forEach(button => button.onclick = () => this.control(button.dataset.action as "pause" | "resume" | "dry-run" | "shadow"));
  }
}

if (typeof document !== "undefined") {
  const panel = new AdminPanel(document.body);
  panel.refresh().catch(error => { document.body.innerHTML = `<main class="shell"><h1>Server unavailable</h1><p>${String(error)}</p></main>`; });
}
