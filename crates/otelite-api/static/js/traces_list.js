// Traces list loading, rendering, pagination, export, and actions.

import { formatTraceEntryDuration, formatTs, startTimeFromNs } from './traces_format.js';

/**
 * Populate the resource-keys datalist for typeahead
 */
async function loadResourceKeys() {
    try {
        const response = await this.apiClient.getResourceKeys('spans');
        const datalist = document.getElementById('traces-resource-keys-list');
        if (!datalist) return;
        datalist.innerHTML = response.keys
            .map(k => `<option value="${k}=">`)
            .join('');
    } catch (_error) {
        // Non-critical; silently ignore
    }
}

/**
 * Load traces from API
 */
async function loadTraces() {
    document.getElementById('traces-list').innerHTML =
        '<div class="loading-state"><span class="spinner-sm"></span> Loading…</div>';
    try {
        // Load recognizer defs in parallel with the first trace query.
        this._ensureAgentFrameworkDefs();

        const params = {
            limit: this.pageSize,
            offset: this.currentPage * this.pageSize,
            ...this.filters
        };
        if (this.filters.sessionId) params.session_id = this.filters.sessionId;

        if (this.trStart !== null) {
            params.start_time = this.trStart.getTime() * 1_000_000;
            params.end_time = (this.trEnd || new Date()).getTime() * 1_000_000;
        }

        // Server only supports '=' and '!=' for attrs. Forward those; keep exists/!exists client-side.
        // 'error' stays synthetic client-side.
        const serverAttrs = this.attrFilters.filter(f =>
            (f.op === '=' || f.op === '!=') && f.key !== 'error' && f.key !== 'slow'
        );
        if (serverAttrs.length > 0) {
            params.attrs = JSON.stringify(serverAttrs);
        }

        const response = await this.apiClient.getTraces(params);
        this.traces = response.traces;
        this._updateObservedModels();
        this._updateObservedSpanKinds();
        this.renderTraces();
        this.updatePagination(response.total);
        this._prefillDateInputsFromTraces(this.traces);
    } catch (error) {
        console.error('Failed to load traces:', error);
        this.showError(`Failed to load traces: ${error.message}`);
    }
}

/**
 * Render traces list
 */
function renderTraces() {
    const container = document.getElementById('traces-list');

    // Populate attr key autocomplete from loaded data
    this._updateAttrKeyDatalist();

    // Server applies '=' and '!=' (except synthetic 'error'/'slow'). Remaining filters apply client-side.
    const clientFilters = this.attrFilters.filter(f =>
        f.op === 'exists' || f.op === '!exists' || f.key === 'error' || f.key === 'slow'
    );
    const displayTraces = clientFilters.length > 0
        ? this.traces.filter(trace => this._matchesAttrFilters(trace, clientFilters))
        : this.traces;

    if (displayTraces.length === 0) {
        container.innerHTML = '<div class="empty-state">No traces found</div>';
        return;
    }

    container.innerHTML = displayTraces.map(trace => this.renderTraceEntry(trace)).join('');

    // Attach click handlers
    container.querySelectorAll('.trace-entry').forEach((entry, index) => {
        entry.addEventListener('click', () => this.selectTrace(displayTraces[index].trace_id));
    });

    this._updateSessionBanner();
}

function _updateSessionBanner() {
    const banner = document.getElementById('session-banner');
    if (!banner) return;
    if (!this.filters.sessionId) {
        banner.style.display = 'none';
        return;
    }
    banner.style.cssText = `
            display: flex; align-items: center; gap: 0.75rem;
            padding: 0.5rem 0.75rem;
            background: var(--bg-secondary);
            border: 1px solid var(--border-color);
            border-radius: 6px;
            margin-bottom: 0.5rem;
            font-size: 0.85rem;
        `;
    banner.innerHTML = `
            <span style="color:var(--text-secondary);">Filtered by session:</span>
            <code style="color:var(--accent-color);word-break:break-all;">${this.escapeHtml(this.filters.sessionId)}</code>
            <button id="session-report-btn" class="btn btn-secondary btn-sm">Session Report</button>
        `;
    document.getElementById('session-report-btn').addEventListener('click', () => {
        this.openSessionDiagnoseModal(this.filters.sessionId);
    });
}

/**
 * Render a single trace entry
 */
function renderTraceEntry(trace) {
    const startTime = startTimeFromNs(trace.start_time);
    const durationMs = trace.duration / 1000000;
    const duration = formatTraceEntryDuration(trace.duration);
    const errorClass = trace.has_errors ? 'trace-error' : '';
    const isSlowTrace = durationMs > 30_000;
    const durationClass = isSlowTrace ? 'trace-duration trace-duration-slow' : 'trace-duration';

    // Extract session/model tags if present on the root span metadata.
    const sessionId = trace.session_id || null;
    const model = trace.model || null;
    const sessionBadge = sessionId
        ? `<span class="trace-tag trace-tag-session" title="Session: ${this.escapeHtml(sessionId)}">session</span>`
        : '';
    const modelBadge = model
        ? `<span class="trace-tag trace-tag-model" title="${this.escapeHtml(model)}">${this.escapeHtml(model.replace(/^.*\//,'').substring(0,24))}</span>`
        : '';

    return `
            <div class="trace-entry ${errorClass}" data-trace-id="${trace.trace_id}">
                <div class="trace-header">
                    <span class="trace-time">${formatTs(startTime)}</span>
                    <span class="trace-name">${this.escapeHtml(trace.root_span_name)}</span>
                    ${sessionBadge}${modelBadge}
                    <span class="${durationClass}">${duration}</span>
                    <span class="trace-spans">${trace.span_count} spans</span>
                    ${trace.has_errors ? '<span class="trace-error-badge">ERROR</span>' : ''}
                </div>
                <div class="trace-meta">
                    <span class="trace-id-short" title="${trace.trace_id}">${trace.trace_id.substring(0, 16)}…</span>
                    ${trace.service_names.length > 0 ? `<span class="trace-services">${trace.service_names.join(', ')}</span>` : ''}
                </div>
            </div>
        `;
}

/**
 * Toggle auto-refresh
 */
function toggleAutoRefresh(enabled) {
    this.autoRefresh = enabled;

    if (enabled) {
        this.refreshInterval = setInterval(() => this.loadTraces(), 5000);
    } else {
        if (this.refreshInterval) {
            clearInterval(this.refreshInterval);
            this.refreshInterval = null;
        }
    }
}

/**
 * Export traces
 */
async function exportTraces() {
    try {
        const params = {
            format: 'json',
            ...this.filters
        };

        const blob = await this.apiClient.exportTraces(params);
        const url = window.URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = 'traces.json';
        document.body.appendChild(a);
        a.click();
        window.URL.revokeObjectURL(url);
        document.body.removeChild(a);
    } catch (error) {
        console.error('Failed to export traces:', error);
        this.showError('Failed to export traces');
    }
}

/**
 * Previous page
 */
function previousPage() {
    if (this.currentPage > 0) {
        this.currentPage--;
        this.loadTraces();
    }
}

/**
 * Next page
 */
function nextPage() {
    this.currentPage++;
    this.loadTraces();
}

/**
 * Update pagination info
 */
function updatePagination(total) {
    const pageInfo = document.getElementById('trace-page-info');
    const totalPages = Math.ceil(total / this.pageSize);
    pageInfo.textContent = `Page ${this.currentPage + 1} of ${totalPages} (${total} total)`;

    document.getElementById('prev-trace-page').disabled = this.currentPage === 0;
    document.getElementById('next-trace-page').disabled = this.currentPage >= totalPages - 1;
}

/**
 * Show error message
 */
function showError(message) {
    const container = document.getElementById('traces-list');
    container.innerHTML = `<div class="error-message">${message}</div>`;
}

export {
    loadResourceKeys,
    loadTraces,
    renderTraces,
    _updateSessionBanner,
    renderTraceEntry,
    toggleAutoRefresh,
    exportTraces,
    previousPage,
    nextPage,
    updatePagination,
    showError,
};
