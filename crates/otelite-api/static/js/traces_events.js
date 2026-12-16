// Traces view event wiring, time-range inputs, and panel resizing.

function attachEventListeners() {
    document.getElementById('refresh-traces').addEventListener('click', () => this.loadTraces());
    document.getElementById('export-traces').addEventListener('click', () => this.exportTraces());
    document.getElementById('auto-refresh-traces').addEventListener('change', (e) => this.toggleAutoRefresh(e.target.checked));
    document.getElementById('apply-trace-filters').addEventListener('click', () => this.applyFilters());
    document.getElementById('clear-trace-filters').addEventListener('click', () => this.clearFilters());
    document.getElementById('prev-trace-page').addEventListener('click', () => this.previousPage());
    document.getElementById('next-trace-page').addEventListener('click', () => this.nextPage());
    this.attachHorizontalDragResize(
        document.getElementById('traces-list'),
        document.getElementById('traces-h-handle')
    );

    // Time-range bar
    document.getElementById('tr-preset-traces').addEventListener('change', (e) => {
        const hours = e.target.value ? parseFloat(e.target.value) : null;
        if (hours !== null) {
            const now = new Date();
            this.trEnd = now;
            this.trStart = new Date(now.getTime() - hours * 3600000);
            this.trWindowHours = hours;
            this._syncDateInputs('traces');
        } else {
            this.trStart = null;
            this.trEnd = null;
            this.trWindowHours = null;
            this._syncDateInputs('traces');
        }
        this.currentPage = 0;
        this.loadTraces();
    });

    document.getElementById('tr-start-traces').addEventListener('change', () => this._onDateInputChange('traces'));
    document.getElementById('tr-end-traces').addEventListener('change', () => this._onDateInputChange('traces'));

    document.getElementById('tr-prev-traces').addEventListener('click', () => {
        const window = (this.trWindowHours || 1) * 3600000;
        const end = (this.trEnd || new Date()).getTime() - window;
        const start = (this.trStart ? this.trStart.getTime() : end - window) - window;
        this.trEnd = new Date(end);
        this.trStart = new Date(start);
        this._syncDateInputs('traces');
        document.getElementById('tr-preset-traces').value = '';
        this.currentPage = 0;
        this.loadTraces();
    });

    document.getElementById('tr-next-traces').addEventListener('click', () => {
        const now = Date.now();
        const window = (this.trWindowHours || 1) * 3600000;
        let end = (this.trEnd || new Date()).getTime() + window;
        if (end > now) end = now;
        this.trEnd = new Date(end);
        this.trStart = new Date(end - window);
        this._syncDateInputs('traces');
        document.getElementById('tr-preset-traces').value = '';
        this.currentPage = 0;
        this.loadTraces();
    });

    document.getElementById('tr-now-traces').addEventListener('click', () => {
        const now = new Date();
        const window = (this.trWindowHours || 1) * 3600000;
        this.trEnd = now;
        this.trStart = new Date(now.getTime() - window);
        this._syncDateInputs('traces');
        document.getElementById('tr-preset-traces').value = '';
        this.currentPage = 0;
        this.loadTraces();
    });

    // Attribute filter bar
    document.getElementById('add-attr-filter-traces').addEventListener('click', () => this._addAttrFilter());
    document.getElementById('attr-val-traces').addEventListener('keydown', (e) => {
        if (e.key === 'Enter') this._addAttrFilter();
    });
    document.getElementById('quick-filter-slow-traces').addEventListener('click', () => {
        // Client-side filter: keep only traces whose duration exceeds 30 s.
        // We re-use the synthetic 'error' filter mechanism — add a 'slow' key
        // that the client filter matches on duration.
        this.attrFilters.push({ key: 'slow', op: 'exists', value: '' });
        this._renderAttrChips();
        this.renderTraces();
    });

    document.getElementById('quick-filter-errors-traces').addEventListener('click', () => {
        this.attrFilters.push({ key: 'error', op: '=', value: 'true' });
        this._renderAttrChips();
        this.renderTraces();
    });

    const modelSel = document.getElementById('model-filter-traces');
    if (modelSel) {
        modelSel.addEventListener('change', (e) => {
            this.filters.model = e.target.value || null;
            this.currentPage = 0;
            this.loadTraces();
        });
    }
}

function _syncDateInputs(suffix) {
    const startEl = document.getElementById(`tr-start-${suffix}`);
    const endEl = document.getElementById(`tr-end-${suffix}`);
    if (startEl) startEl.value = this.trStart ? this._toDatetimeLocal(this.trStart) : '';
    if (endEl) endEl.value = this.trEnd ? this._toDatetimeLocal(this.trEnd) : '';
}

// When the user has no explicit range ("All time"), show what range the
// query actually covered by populating the date inputs from returned
// traces. Visual only — trStart/trEnd are not mutated.
function _prefillDateInputsFromTraces(traces) {
    if (this.trStart !== null || this.trEnd !== null) return;
    const startEl = document.getElementById('tr-start-traces');
    const endEl = document.getElementById('tr-end-traces');
    if (!startEl || !endEl) return;
    if (!Array.isArray(traces) || traces.length === 0) {
        startEl.value = '';
        endEl.value = '';
        return;
    }
    let minStart = Infinity, maxEnd = -Infinity;
    for (const t of traces) {
        if (typeof t.start_time !== 'number') continue;
        if (t.start_time < minStart) minStart = t.start_time;
        const end = t.start_time + (typeof t.duration === 'number' ? t.duration : 0);
        if (end > maxEnd) maxEnd = end;
    }
    if (!isFinite(minStart) || !isFinite(maxEnd)) return;
    startEl.value = this._toDatetimeLocal(new Date(minStart / 1_000_000));
    endEl.value = this._toDatetimeLocal(new Date(maxEnd / 1_000_000));
}

function _toDatetimeLocal(date) {
    const pad = n => String(n).padStart(2, '0');
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function _parseDatetimeInput(str) {
    if (!str) return null;
    const normalized = str.trim().replace('T', ' ');
    const m = normalized.match(/^(\d{4}-\d{2}-\d{2})(?:\s+(\d{2}:\d{2}))?$/);
    if (!m) return null;
    return new Date(`${m[1]}T${m[2] || '00:00'}`);
}

function _onDateInputChange(suffix) {
    const startEl = document.getElementById(`tr-start-${suffix}`);
    const endEl = document.getElementById(`tr-end-${suffix}`);
    const startVal = startEl ? startEl.value : '';
    const endVal = endEl ? endEl.value : '';
    this.trStart = this._parseDatetimeInput(startVal);
    this.trEnd = this._parseDatetimeInput(endVal);
    if (this.trStart && this.trEnd) {
        this.trWindowHours = (this.trEnd.getTime() - this.trStart.getTime()) / 3600000;
    }
    const presetEl = document.getElementById(`tr-preset-${suffix}`);
    if (presetEl) presetEl.value = '';
    this.currentPage = 0;
    this.loadTraces();
}

function attachHorizontalDragResize(leftPanel, handle) {
    if (!leftPanel || !handle) return;
    let startX, startW;
    handle.addEventListener('mousedown', e => {
        startX = e.clientX;
        startW = leftPanel.offsetWidth;
        handle.classList.add('dragging');
        const onMove = e => {
            const newW = Math.max(180, Math.min(600, startW + (e.clientX - startX)));
            leftPanel.style.width = newW + 'px';
        };
        const onUp = () => {
            handle.classList.remove('dragging');
            document.removeEventListener('mousemove', onMove);
            document.removeEventListener('mouseup', onUp);
        };
        document.addEventListener('mousemove', onMove);
        document.addEventListener('mouseup', onUp);
        e.preventDefault();
    });
}

export {
    attachEventListeners,
    _syncDateInputs,
    _prefillDateInputsFromTraces,
    _toDatetimeLocal,
    _parseDatetimeInput,
    _onDateInputChange,
    attachHorizontalDragResize,
};
