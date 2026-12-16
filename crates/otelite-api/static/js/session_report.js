// Session report modal shell and fetch flow.

async function openSessionDiagnoseModal(sessionId) {
    this._openModal({
        id: 'session-diagnose-modal',
        headerHtml: `
            <div style="display:flex;align-items:center;justify-content:space-between;padding:1rem 1.25rem;border-bottom:1px solid var(--border-color);flex-shrink:0;">
                <h3 style="font-size:1rem;font-weight:600;">Session Report</h3>
                <button id="close-session-diagnose" class="btn btn-secondary btn-sm">× Close</button>
            </div>`,
        bodyHtml: `
            <div id="session-diagnose-body" style="flex:1;overflow-y:auto;padding:1.25rem;">
                <div style="text-align:center;color:var(--text-secondary);padding:2rem;">Loading…</div>
            </div>
        `,
    });

    try {
        const data = await this.apiClient.getSessionDiagnose(sessionId);
        // Session context (spans/logs/metrics, issue #134) is
        // best-effort: the report renders even if the fetch fails.
        // It is bounded to the session's own period (±5 min:
        // session.created can precede the first LLM interaction by up
        // to ~0.25s, measured) so storage never pays for a
        // full-history scan.
        let context = null;
        const starts = (data.interactions || []).map(i => i.start_time_ns).filter(n => Number.isFinite(n));
        if (starts.length) {
            const marginNs = 5 * 60 * 1_000_000_000;
            const startNs = Math.min(...starts) - marginNs;
            const endNs = Math.max(...(data.interactions || []).map(
                i => i.start_time_ns + (i.duration_ms || 0) * 1_000_000,
            )) + marginNs;
            context = await this.apiClient
                .getSessionContext(sessionId, { start_time: startNs, end_time: endNs })
                .catch(() => null);
        }
        document.getElementById('session-diagnose-body').innerHTML =
            this._renderSessionDiagnose(data) + this._renderSessionContext(sessionId, context);
    } catch (e) {
        document.getElementById('session-diagnose-body').innerHTML =
            `<div style="color:var(--error-color);padding:1rem;">Failed to load session report: ${this.escapeHtml(e.message)}</div>`;
    }
}

export { openSessionDiagnoseModal };
