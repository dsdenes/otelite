// Trace detail waterfall: selection, detail header, and span tree construction.

import { formatSpanDurationMs, formatTs, startTimeFromNs } from './traces_format.js';

/**
 * Select and display trace details
 */
async function selectTrace(traceId, spanId) {
    try {
        // Mark the selected entry
        document.querySelectorAll('.trace-entry').forEach(el => {
            el.classList.toggle('selected', el.dataset.traceId === traceId);
        });
        const trace = await this.apiClient.getTrace(traceId);
        this.selectedTrace = trace;
        this.collapsedSpans = new Set();
        this._updateObservedSpanKinds();
        this.renderTraceDetail(trace);
        if (spanId) {
            this._focusSpanRow(spanId);
        }
    } catch (error) {
        console.error('Failed to load trace details:', error);
        this.showError('Failed to load trace details');
    }
}

/**
 * Scroll a span row into view and flash-highlight it (deep-link target,
 * e.g. jumping to the retried llm_request span from the analytics view).
 */
function _focusSpanRow(spanId) {
    requestAnimationFrame(() => {
        const row = document.querySelector(`.span-row[data-row-span-id="${spanId}"]`);
        if (!row) return;
        row.scrollIntoView({ block: 'center' });
        row.classList.add('span-row-flash');
        setTimeout(() => row.classList.remove('span-row-flash'), 3000);
    });
}

/**
 * Render trace detail view with waterfall
 */
function renderTraceDetail(trace) {
    const container = document.getElementById('trace-detail');

    const duration = formatSpanDurationMs(trace.duration);
    const startTime = startTimeFromNs(trace.start_time);

    // Build span tree
    const spanTree = this.buildSpanTree(trace.spans);

    const zoomPct = Math.round(this.zoomLevel * 100);
    container.innerHTML = `
            <div class="trace-detail-body">
                <div class="trace-detail-header">
                    <h3>${this.escapeHtml(trace.root_span_name ?? 'Trace Details')}</h3>
                    <div style="display:flex;align-items:center;gap:0.5rem;flex-wrap:wrap;">
                        <span class="trace-duration">${duration}ms · ${trace.span_count} spans</span>
                        ${(() => {
                            const sessionId = trace.spans?.reduce((found, s) => found || s.attributes?.['session.id'], null);
                            return sessionId ? `<button class="btn btn-primary btn-sm" onclick="window.app.views.traces.openSessionDiagnoseModal('${this.escapeHtml(sessionId)}');return false;">Session Report</button>` : '';
                        })()}
                        <button id="expand-all-spans" class="btn btn-secondary btn-sm">Expand all</button>
                        <button id="collapse-all-spans" class="btn btn-secondary btn-sm">Collapse all</button>
                        <span style="width:1px;height:1.2em;background:var(--border-color);display:inline-block;margin:0 0.2rem;"></span>
                        <button id="zoom-out-spans" class="btn btn-secondary btn-sm" title="Zoom out">−</button>
                        <span id="zoom-level-label" style="font-size:0.8rem;min-width:2.8rem;text-align:center;color:var(--text-secondary)">${zoomPct}%</span>
                        <button id="zoom-in-spans" class="btn btn-secondary btn-sm" title="Zoom in">+</button>
                        <button id="zoom-reset-spans" class="btn btn-secondary btn-sm" title="Reset zoom">1:1</button>
                    </div>
                </div>
                <div class="trace-info">
                    <div class="trace-info-item"><strong>Trace ID:</strong> <a class="trace-link" onclick="window.app.navigateToLogs('${this.escapeHtml(trace.trace_id)}');return false;" href="#" title="View logs for this trace"><code>${this.escapeHtml(trace.trace_id)}</code></a></div>
                    <div class="trace-info-item"><strong>Start:</strong> ${formatTs(startTime)}</div>
                    ${trace.service_names.length > 0 ? `<div class="trace-info-item"><strong>Services:</strong> ${this.escapeHtml(trace.service_names.join(', '))}</div>` : ''}
                    ${(() => {
                        const firstSpan = trace.spans?.[0];
                        const res = firstSpan?.resource?.attributes ?? {};
                        const items = ['service.version','host.arch','os.type','os.version'].filter(k => res[k]).map(k => `${k}=${res[k]}`).join(' · ');
                        return items ? `<div class="trace-info-item"><strong>Host:</strong> ${this.escapeHtml(items)}</div>` : '';
                    })()}
                </div>
                <div class="trace-waterfall">
                    <div class="span-kind-legend">
                        <span class="span-kind-legend-item"><span class="span-kind-dot" style="background:#3b82f6"></span>server</span>
                        <span class="span-kind-legend-item"><span class="span-kind-dot" style="background:#a855f7"></span>client</span>
                        <span class="span-kind-legend-item"><span class="span-kind-dot" style="background:#6366f1"></span>internal</span>
                        <span class="span-kind-legend-item"><span class="span-kind-dot" style="background:#f59e0b"></span>producer</span>
                        <span class="span-kind-legend-item"><span class="span-kind-dot" style="background:#22c55e"></span>consumer</span>
                        <span class="span-kind-legend-item"><span class="span-kind-dot" style="background:#ef4444"></span>error</span>
                        <span style="margin-left:auto;font-size:0.72rem;color:var(--text-secondary)">Click any row for details</span>
                    </div>
                    <div class="waterfall-zoom-content" style="width:${zoomPct}%;min-width:100%;">
                        <div class="waterfall-spans">
                            ${this.renderSpanTree(spanTree, trace.start_time, trace.duration)}
                        </div>
                    </div>
                </div>
            </div>
            <div id="span-detail-panel" class="span-detail-panel" style="display: none;"></div>
        `;

    // Attach click handlers to span bars
    this.attachSpanClickHandlers(trace);
}

/**
 * Build hierarchical span tree
 */
function buildSpanTree(spans) {
    const spanMap = new Map();
    const roots = [];

    // Create map of all spans
    spans.forEach(span => {
        spanMap.set(span.span_id, { ...span, children: [] });
    });

    // Build tree structure
    spans.forEach(span => {
        const node = spanMap.get(span.span_id);
        if (span.parent_span_id && spanMap.has(span.parent_span_id)) {
            spanMap.get(span.parent_span_id).children.push(node);
        } else {
            roots.push(node);
        }
    });

    return roots;
}

export {
    selectTrace,
    _focusSpanRow,
    renderTraceDetail,
    buildSpanTree,
};
