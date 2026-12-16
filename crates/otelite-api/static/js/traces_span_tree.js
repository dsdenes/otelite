// Span waterfall rows: kind mapping, descendant counts, GenAI badges, and tree rendering.

import { formatSpanDurationMs } from './traces_format.js';
import { extractGenAiInfo } from './traces_genai_render.js';

/**
 * Map span kind number/string to a CSS class name
 */
function spanKindClass(kind) {
    const kindNames = ['unspecified', 'internal', 'server', 'client', 'producer', 'consumer'];
    if (typeof kind === 'number') {
        return `span-kind-${kindNames[kind] ?? 'unspecified'}`;
    }
    return `span-kind-${String(kind).toLowerCase()}`;
}

/**
 * Collect the set of span IDs that have at least one child.
 */
function collectParentIds(spans, result = new Set()) {
    for (const span of spans) {
        if (span.children.length > 0) {
            result.add(span.span_id);
            this.collectParentIds(span.children, result);
        }
    }
    return result;
}

/**
 * Count total descendants of a span node.
 */
function countDescendants(span) {
    let count = 0;
    for (const child of span.children) {
        count += 1 + this.countDescendants(child);
    }
    return count;
}

/**
 * Build a compact inline GenAI badge string for waterfall rows.
 * Returns an HTML string or empty string if not a GenAI span.
 */
function buildGenAiWaterfallBadge(span) {
    const attrs = span.attributes || {};
    const info = this.extractGenAiInfo(attrs);
    if (!info) return '';

    if (info.isToolCall) {
        const toolLabel = info.toolName ? this.escapeHtml(info.toolName) : 'tool';
        return `<span class="genai-waterfall-badge genai-wb-tool">\uD83D\uDD27 ${toolLabel}</span>`;
    }

    const model = info.responseModel || info.model;
    const hasTokens = info.inputTokens !== null || info.outputTokens !== null;

    // Cache state pill alongside tokens.
    let cachePill = '';
    if (hasTokens && info.cacheReadTokens != null) {
        const total = (info.inputTokens ?? 0) + (info.cacheReadTokens ?? 0) + (info.cacheCreationTokens ?? 0);
        if (total > 0) {
            if (info.cacheReadTokens === 0 && (info.cacheCreationTokens ?? 0) > 50_000) {
                cachePill = '<span class="cache-state-badge cache-state-cold">COLD</span>';
            } else if (info.cacheReadTokens / total >= 0.8) {
                cachePill = '<span class="cache-state-badge cache-state-hot">HOT</span>';
            } else if (info.cacheReadTokens > 0) {
                cachePill = '<span class="cache-state-badge cache-state-warming">WARM</span>';
            }
        }
    }

    let badgeText = '';
    if (model && hasTokens) {
        const inTok = (info.inputTokens ?? 0).toLocaleString();
        const outTok = (info.outputTokens ?? 0).toLocaleString();
        badgeText = `${this.escapeHtml(model)} \u00b7 ${inTok}\u2192${outTok}`;
    } else if (model) {
        badgeText = this.escapeHtml(model);
    } else if (hasTokens) {
        const inTok = (info.inputTokens ?? 0).toLocaleString();
        const outTok = (info.outputTokens ?? 0).toLocaleString();
        badgeText = `${inTok}\u2192${outTok}`;
    }

    if (!badgeText) return cachePill;
    return `<span class="genai-waterfall-badge genai-wb-llm">${badgeText}</span>${cachePill}`;
}

/**
 * Render span tree as waterfall
 */
function renderSpanTree(spans, traceStart, traceDuration, depth = 0, parentIds = null) {
    if (parentIds === null) {
        parentIds = this.collectParentIds(spans);
    }
    return spans.map(span => {
        const startOffset = ((span.start_time - traceStart) / traceDuration) * 100;
        const width = Math.max((span.duration / traceDuration) * 100, 0.5);
        const duration = formatSpanDurationMs(span.duration);
        const hasError = typeof span.status === 'string'
            ? span.status.toUpperCase() === 'ERROR'
            : span.status && span.status.code === 'Error';
        const kindClass = this.spanKindClass(span.kind);
        const kindLabel = typeof span.kind === 'number'
            ? ['?', 'internal', 'server', 'client', 'producer', 'consumer'][span.kind] ?? '?'
            : String(span.kind ?? '?');
        const hasChildren = span.children.length > 0;
        const descCount = hasChildren ? this.countDescendants(span) : 0;
        const toggleBtn = hasChildren
            ? `<span class="span-toggle" data-toggle-id="${span.span_id}" title="Collapse/expand">&#9660;</span>`
            : `<span class="span-toggle-spacer"></span>`;
        const collapsedCountEl = hasChildren
            ? `<span class="collapsed-count" data-count-id="${span.span_id}" style="display:none">(+${descCount})</span>`
            : '';
        const genAiBadge = this.buildGenAiWaterfallBadge(span);

        // Retried LLM call: the span carries one gen_ai.request.attempt
        // event per attempt. The first attempt failed before any complete
        // data (e.g. a dropped stream); the retry succeeded, so the span
        // status is OK and would otherwise look unremarkable.
        const attemptEvents = (span.events || []).filter(e => e && e.name === 'gen_ai.request.attempt');
        const retryBadge = attemptEvents.length > 1
            ? `<span class="span-retry-badge" title="Retried: ${attemptEvents.length} attempts — the first failed before any complete data was received; the retry succeeded. Open the span to see the attempt events.">↻${attemptEvents.length}</span>`
            : '';

        const spanDurMs = span.duration / 1_000_000;
        const isSlowSpan = spanDurMs > 5_000;
        const slowBadge = isSlowSpan
            ? `<span class="span-slow-badge" title="${spanDurMs >= 60000 ? Math.floor(spanDurMs/60000)+'m' : duration+'ms'} — slow span">slow</span>`
            : '';
        return `
                <div class="span-row${isSlowSpan ? ' span-row-slow' : ''}" data-row-span-id="${span.span_id}" style="padding-left: ${depth * 16 + 4}px;">
                    <div class="span-info">
                        ${toggleBtn}
                        <span class="span-name ${hasError ? 'span-error' : ''}" title="${this.escapeHtml(span.name)}">${this.escapeHtml(span.name)}${collapsedCountEl}</span>
                        ${genAiBadge}
                        ${retryBadge}
                        <span class="span-kind">${this.escapeHtml(kindLabel)}</span>
                        ${slowBadge}
                        <span class="span-duration${isSlowSpan ? ' span-duration-slow' : ''}">${duration}ms</span>
                    </div>
                    <div class="span-bar-container">
                        <div class="span-bar ${hasError ? 'span-bar-error' : kindClass}"
                             style="left: ${startOffset}%; width: ${width}%;"
                             data-span-id="${span.span_id}"
                             title="${this.escapeHtml(span.name)}: ${duration}ms">
                        </div>
                    </div>
                </div>
                ${hasChildren ? this.renderSpanTree(span.children, traceStart, traceDuration, depth + 1, parentIds) : ''}
            `;
    }).join('');
}

export {
    spanKindClass,
    collectParentIds,
    countDescendants,
    buildGenAiWaterfallBadge,
    renderSpanTree,
};
