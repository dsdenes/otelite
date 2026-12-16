/**
 * Traces View - Display and interact with distributed traces
 */

import { renderTracesShell } from './traces_shell.js';
import { installTracesViewMethods } from './traces_view_methods.js';

class TracesView {
    constructor(apiClient) {
        this.apiClient = apiClient;
        this.traces = [];
        this.selectedTrace = null;
        this.filters = {
            traceId: '',
            service: '',
            resource: '',
            search: '',
            startTime: null,
            endTime: null,
            sessionId: null,
            conversation_id: null,
            model: null
        };
        this.attrFilters = [];
        this.observedModels = new Set();
        this.observedSpanKinds = new Set();
        // Default time window: 1 day. Loading "all time" was the dominant
        // contributor to slow Traces page mounts.
        const now = new Date();
        this.trWindowHours = 24;
        this.trEnd = now;
        this.trStart = new Date(now.getTime() - this.trWindowHours * 3600000);
        this.currentPage = 0;
        this.pageSize = 50;
        this.autoRefresh = false;
        this.refreshInterval = null;
        this.collapsedSpans = new Set();
        this.zoomLevel = 1.0;
        // Agent-framework recognizer definitions, fetched lazily from the
        // server (see /api/genai/agent_framework_defs). Populated on first
        // render via _ensureAgentFrameworkDefs().
        this.agentFrameworkDefs = null;
    }

    async _ensureAgentFrameworkDefs() {
        if (this.agentFrameworkDefs !== null) return;
        try {
            this.agentFrameworkDefs = await this.apiClient.getAgentFrameworkDefs();
        } catch {
            // Fall back to empty list — framework sections simply won't render.
            this.agentFrameworkDefs = [];
        }
    }

    /**
     * Render the traces view
     */
    render() {
        const container = document.getElementById('traces-view');
        container.innerHTML = renderTracesShell();

        this.attachEventListeners();
        this._syncDateInputs('traces');
        this.loadTraces();
        this.loadResourceKeys();
    }

    /**
     * Escape HTML to prevent XSS
     */
    escapeHtml(text) {
        const div = document.createElement('div');
        div.textContent = text;
        return div.innerHTML;
    }

    /**
     * Cleanup when view is destroyed
     */
    destroy() {
        if (this.refreshInterval) {
            clearInterval(this.refreshInterval);
        }
    }
}

installTracesViewMethods(TracesView);

// Export for use in app.js
window.TracesView = TracesView;
export { TracesView };
