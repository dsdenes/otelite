// Traces filter actions, attribute filter chips, and observed-value controls.

function applyFilters() {
    this.filters.traceId = document.getElementById('trace-id-filter').value;
    this.filters.service = document.getElementById('service-filter').value;
    this.filters.resource = document.getElementById('traces-resource-filter').value;
    this.filters.search = document.getElementById('search-traces').value;
    // Time range state is managed live by the time-range-bar controls
    this.currentPage = 0;
    this.loadTraces();
}

function clearFilters() {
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
    this._renderAttrChips();
    this.trStart = null;
    this.trEnd = null;
    this.trWindowHours = null;
    document.getElementById('trace-id-filter').value = '';
    document.getElementById('service-filter').value = '';
    document.getElementById('traces-resource-filter').value = '';
    document.getElementById('search-traces').value = '';
    document.getElementById('tr-preset-traces').value = '';
    const modelSel = document.getElementById('model-filter-traces');
    if (modelSel) modelSel.value = '';
    this._syncDateInputs('traces');
    this.currentPage = 0;
    this.loadTraces();
}

function _addAttrFilter() {
    const key = document.getElementById('attr-key-traces').value.trim();
    const op = document.getElementById('attr-op-traces').value;
    const value = document.getElementById('attr-val-traces').value.trim();
    if (!key) return;
    if ((op === '=' || op === '!=') && value === '') return;
    this.attrFilters.push({ key, op, value });
    document.getElementById('attr-key-traces').value = '';
    document.getElementById('attr-val-traces').value = '';
    document.getElementById('attr-op-traces').value = '=';
    this._renderAttrChips();
    this.renderTraces();
}

function _renderAttrChips() {
    const container = document.getElementById('attr-chips-traces');
    if (!container) return;
    container.innerHTML = this.attrFilters.map((f, i) => {
        const label = (f.op === 'exists' || f.op === '!exists')
            ? `${f.key} ${f.op}`
            : `${f.key}${f.op}${f.value}`;
        return `<span class="attr-chip">${this.escapeHtml(label)}<button class="chip-remove" data-index="${i}" title="Remove">&#215;</button></span>`;
    }).join('');
    container.querySelectorAll('.chip-remove').forEach(btn => {
        btn.addEventListener('click', () => {
            const idx = parseInt(btn.getAttribute('data-index'), 10);
            this.attrFilters.splice(idx, 1);
            this._renderAttrChips();
            this.renderTraces();
        });
    });
}

function _updateAttrKeyDatalist() {
    const datalist = document.getElementById('attr-keys-traces-list');
    if (!datalist) return;
    const keys = new Set();
    // 'error' is always a useful synthetic key for has_errors
    keys.add('error');
    for (const trace of this.traces) {
        if (trace.attributes) {
            for (const k of Object.keys(trace.attributes)) keys.add(k);
        }
    }
    datalist.innerHTML = Array.from(keys).map(k => `<option value="${this.escapeHtml(k)}">`).join('');
}

function _updateObservedModels() {
    for (const trace of this.traces) {
        if (Array.isArray(trace.models)) {
            for (const m of trace.models) if (m) this.observedModels.add(String(m));
        }
        const attrs = trace.attributes || {};
        if (attrs['gen_ai.request.model']) this.observedModels.add(String(attrs['gen_ai.request.model']));
        if (attrs['gen_ai.response.model']) this.observedModels.add(String(attrs['gen_ai.response.model']));
    }
    const sel = document.getElementById('model-filter-traces');
    if (!sel) return;
    if (this.observedModels.size === 0) {
        sel.classList.add('hidden');
        return;
    }
    sel.classList.remove('hidden');
    const current = this.filters.model || '';
    const sorted = Array.from(this.observedModels).sort();
    sel.innerHTML = '<option value="">All models</option>' +
        sorted.map(m => `<option value="${this.escapeHtml(m)}"${m === current ? ' selected' : ''}>${this.escapeHtml(m)}</option>`).join('');
}

function _updateObservedSpanKinds() {
    const KNOWN = ['LLM', 'CHAIN', 'RETRIEVER', 'EMBEDDING', 'TOOL', 'AGENT', 'RERANKER', 'GUARDRAIL'];
    for (const trace of this.traces) {
        const attrs = trace.attributes || {};
        const k = attrs['openinference.span.kind'];
        if (k) this.observedSpanKinds.add(String(k).toUpperCase());
    }
    if (this.selectedTrace && Array.isArray(this.selectedTrace.spans)) {
        for (const span of this.selectedTrace.spans) {
            const k = span.attributes && span.attributes['openinference.span.kind'];
            if (k) this.observedSpanKinds.add(String(k).toUpperCase());
        }
    }
    const container = document.getElementById('span-kind-chips-traces');
    if (!container) return;
    if (this.observedSpanKinds.size === 0) {
        container.classList.add('hidden');
        container.innerHTML = '';
        return;
    }
    container.classList.remove('hidden');
    const activeKinds = new Set(
        this.attrFilters
            .filter(f => f.key === 'openinference.span.kind' && f.op === '=')
            .map(f => String(f.value).toUpperCase())
    );
    const chips = KNOWN
        .filter(k => this.observedSpanKinds.has(k))
        .map(k => {
            const active = activeKinds.has(k) ? ' active' : '';
            return `<button class="span-kind-chip${active}" data-kind="${this.escapeHtml(k)}">${this.escapeHtml(k)}</button>`;
        })
        .join('');
    container.innerHTML = chips;
    container.querySelectorAll('.span-kind-chip').forEach(btn => {
        btn.addEventListener('click', () => {
            const kind = btn.getAttribute('data-kind');
            const idx = this.attrFilters.findIndex(f =>
                f.key === 'openinference.span.kind' && f.op === '=' &&
                String(f.value).toUpperCase() === String(kind).toUpperCase()
            );
            if (idx >= 0) {
                this.attrFilters.splice(idx, 1);
            } else {
                this.attrFilters.push({ key: 'openinference.span.kind', op: '=', value: kind });
            }
            this._renderAttrChips();
            this.currentPage = 0;
            this.loadTraces();
        });
    });
}

function _matchesAttrFilters(trace, filters = this.attrFilters) {
    const attrs = trace.attributes || {};
    for (const f of filters) {
        // Synthetic 'error' key maps to has_errors boolean
        if (f.key === 'slow') {
            // Synthetic: trace duration > 30 s
            const durationMs = (trace.duration || 0) / 1_000_000;
            const isSlow = durationMs > 30_000;
            if (f.op === 'exists' && !isSlow) return false;
            if (f.op === '!exists' && isSlow) return false;
            continue;
        }
        if (f.key === 'error') {
            const traceErrStr = String(trace.has_errors);
            switch (f.op) {
                case '=':
                    if (traceErrStr !== f.value) return false;
                    break;
                case '!=':
                    if (traceErrStr === f.value) return false;
                    break;
                case 'exists':
                    // has_errors always exists
                    break;
                case '!exists':
                    return false;
            }
            continue;
        }
        const val = f.key in attrs ? attrs[f.key] : undefined;
        switch (f.op) {
            case '=':
                if (String(val) !== f.value) return false;
                break;
            case '!=':
                if (String(val) === f.value) return false;
                break;
            case 'exists':
                if (!(f.key in attrs)) return false;
                break;
            case '!exists':
                if (f.key in attrs) return false;
                break;
        }
    }
    return true;
}

export {
    applyFilters,
    clearFilters,
    _addAttrFilter,
    _renderAttrChips,
    _updateAttrKeyDatalist,
    _updateObservedModels,
    _updateObservedSpanKinds,
    _matchesAttrFilters,
};
