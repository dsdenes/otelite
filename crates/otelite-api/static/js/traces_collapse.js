// Trace detail collapse state, descendant visibility, and span row click handlers.

/**
 * Collect all non-leaf span IDs (spans with children) in the tree.
 */
function collectAllNonLeafIds(spans, result = new Set()) {
    for (const span of spans) {
        if (span.children.length > 0) {
            result.add(span.span_id);
            this.collectAllNonLeafIds(span.children, result);
        }
    }
    return result;
}

/**
 * Collect all descendant span IDs of the given span_id using the tree structure.
 * Walks the rendered tree via data-row-span-id and the original span children map.
 */
function _gatherDescendantIds(spanId, spanNodeMap, result = new Set()) {
    const node = spanNodeMap.get(spanId);
    if (!node) return result;
    for (const child of node.children) {
        result.add(child.span_id);
        this._gatherDescendantIds(child.span_id, spanNodeMap, result);
    }
    return result;
}

/**
 * Build a map from span_id -> span node (with children) from the trace tree.
 */
function _buildSpanNodeMap(spanTree, map = new Map()) {
    for (const node of spanTree) {
        map.set(node.span_id, node);
        if (node.children.length > 0) {
            this._buildSpanNodeMap(node.children, map);
        }
    }
    return map;
}

/**
 * Update DOM visibility for all rows that are descendants of collapsed spans.
 * Also updates toggle arrows and collapsed-count badges.
 */
function _applyCollapseState(spanNodeMap) {
    // For each non-leaf span, decide visibility of its subtree
    // First, show all rows
    document.querySelectorAll('.span-row').forEach(row => {
        row.style.display = '';
    });
    // For each collapsed span, hide all descendants
    for (const collapsedId of this.collapsedSpans) {
        const descendants = this._gatherDescendantIds(collapsedId, spanNodeMap);
        for (const descId of descendants) {
            const row = document.querySelector(`.span-row[data-row-span-id="${descId}"]`);
            if (row) row.style.display = 'none';
        }
        // Update toggle arrow
        const toggle = document.querySelector(`.span-toggle[data-toggle-id="${collapsedId}"]`);
        if (toggle) toggle.innerHTML = '&#9654;';
        // Show collapsed count badge
        const badge = document.querySelector(`.collapsed-count[data-count-id="${collapsedId}"]`);
        if (badge) badge.style.display = '';
    }
    // For expanded spans, make sure arrows point down and badge is hidden
    document.querySelectorAll('.span-toggle[data-toggle-id]').forEach(toggle => {
        const id = toggle.getAttribute('data-toggle-id');
        if (!this.collapsedSpans.has(id)) {
            toggle.innerHTML = '&#9660;';
            const badge = document.querySelector(`.collapsed-count[data-count-id="${id}"]`);
            if (badge) badge.style.display = 'none';
        }
    });
}

/**
 * Attach click handlers to span bars and span toggle buttons
 */
function attachSpanClickHandlers(trace) {
    const spanTree = this.buildSpanTree(trace.spans);
    const spanNodeMap = this._buildSpanNodeMap(spanTree);

    // Entire span row is clickable (not just the bar)
    document.querySelectorAll('.span-row').forEach(row => {
        row.addEventListener('click', (e) => {
            // Let toggle button handle its own click
            if (e.target.closest('.span-toggle')) return;
            const spanId = row.getAttribute('data-row-span-id');
            const span = trace.spans.find(s => s.span_id === spanId);
            if (span) this.showSpanDetail(span, trace);
        });
    });

    // Toggle button click → collapse/expand subtree
    document.querySelectorAll('.span-toggle[data-toggle-id]').forEach(toggle => {
        toggle.addEventListener('click', (e) => {
            e.stopPropagation();
            const spanId = toggle.getAttribute('data-toggle-id');
            if (this.collapsedSpans.has(spanId)) {
                this.collapsedSpans.delete(spanId);
            } else {
                this.collapsedSpans.add(spanId);
            }
            this._applyCollapseState(spanNodeMap);
        });
    });

    // Expand all
    const expandBtn = document.getElementById('expand-all-spans');
    if (expandBtn) {
        expandBtn.addEventListener('click', () => {
            this.collapsedSpans.clear();
            this._applyCollapseState(spanNodeMap);
        });
    }

    // Collapse all
    const collapseBtn = document.getElementById('collapse-all-spans');
    if (collapseBtn) {
        collapseBtn.addEventListener('click', () => {
            const allNonLeaf = this.collectAllNonLeafIds(spanTree);
            this.collapsedSpans = allNonLeaf;
            this._applyCollapseState(spanNodeMap);
        });
    }

    // Zoom controls
    const zoomIn = document.getElementById('zoom-in-spans');
    if (zoomIn) {
        zoomIn.addEventListener('click', () => {
            this.zoomLevel = Math.min(5, this.zoomLevel + 0.5);
            this.renderTraceDetail(trace);
        });
    }
    const zoomOut = document.getElementById('zoom-out-spans');
    if (zoomOut) {
        zoomOut.addEventListener('click', () => {
            this.zoomLevel = Math.max(1, this.zoomLevel - 0.5);
            this.renderTraceDetail(trace);
        });
    }
    const zoomReset = document.getElementById('zoom-reset-spans');
    if (zoomReset) {
        zoomReset.addEventListener('click', () => {
            this.zoomLevel = 1.0;
            this.renderTraceDetail(trace);
        });
    }
}

export {
    collectAllNonLeafIds,
    _gatherDescendantIds,
    _buildSpanNodeMap,
    _applyCollapseState,
    attachSpanClickHandlers,
};
