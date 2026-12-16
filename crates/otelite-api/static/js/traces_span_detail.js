// Span detail panel, full-screen modal, events timeline, and resize handle.

import { formatSpanDurationMs, formatTs, startTimeFromNs } from './traces_format.js';

/**
 * Show detailed information for a span
 */
function showSpanDetail(span, trace) {
    const panel = document.getElementById('span-detail-panel');
    panel.style.display = 'flex';

    const duration = formatSpanDurationMs(span.duration);
    const startTime = startTimeFromNs(span.start_time);
    const hasError = typeof span.status === 'string'
        ? span.status.toUpperCase() === 'ERROR'
        : span.status && span.status.code === 'Error';

    const parent = span.parent_span_id
        ? trace.spans.find(s => s.span_id === span.parent_span_id)
        : null;
    const children = trace.spans.filter(s => s.parent_span_id === span.span_id);

    const kindLabel = typeof span.kind === 'number'
        ? ['?', 'internal', 'server', 'client', 'producer', 'consumer'][span.kind] ?? '?'
        : String(span.kind ?? '?');

    const attrEntries = Object.entries(span.attributes || {});
    const genaiInfo = this.extractGenAiInfo(span.attributes || {});

    const scrollContent = this.buildSpanDetailHTML(span, trace, {
        duration, startTime, hasError, parent, children, kindLabel, attrEntries, genaiInfo
    });

    panel.innerHTML = `
            <div class="span-panel-drag-handle" id="span-panel-drag"></div>
            <div class="span-detail-scroll">
                <div class="span-detail-header-row">
                    <h4 title="${this.escapeHtml(span.name)}">
                        <span class="span-kind">${this.escapeHtml(kindLabel)}</span>
                        ${this.escapeHtml(span.name)}
                        <span class="${hasError ? 'status-error' : 'status-ok'}" style="font-size:0.8rem;font-weight:400;margin-left:0.5rem;">${hasError ? '⚠ ERROR' : '✓ OK'}</span>
                    </h4>
                    <div style="display:flex;gap:0.5rem;flex-shrink:0;">
                        <button id="expand-span-detail" class="btn btn-secondary btn-sm" title="Full screen">&#x26F6;</button>
                        <button id="close-span-detail" class="btn btn-secondary btn-sm" title="Close">×</button>
                    </div>
                </div>
                ${scrollContent}
            </div>
        `;

    document.getElementById('close-span-detail').addEventListener('click', () => {
        panel.style.display = 'none';
    });

    document.getElementById('expand-span-detail').addEventListener('click', () => {
        this.openSpanModal(span, trace, { duration, startTime, hasError, parent, children, kindLabel, attrEntries, genaiInfo });
    });

    this.attachDragResize(panel, document.getElementById('span-panel-drag'));
}

function buildSpanDetailHTML(span, trace, { duration, startTime, hasError, parent, children, kindLabel, attrEntries, genaiInfo }) {
    return `
            <div class="span-detail-section">
                <h5>Info</h5>
                <div class="span-attrs-grid">
                    <div class="span-attr-row"><span class="span-attr-key">duration</span><span class="span-attr-val">${duration}ms</span></div>
                    <div class="span-attr-row"><span class="span-attr-key">start</span><span class="span-attr-val">${formatTs(startTime)}</span></div>
                    <div class="span-attr-row"><span class="span-attr-key">status</span><span class="span-attr-val">${span.status?.code ?? 'Unset'}${span.status?.message ? ': ' + this.escapeHtml(span.status.message) : ''}</span></div>
                    <div class="span-attr-row"><span class="span-attr-key">span_id</span><span class="span-attr-val">${span.span_id}</span></div>
                    <div class="span-attr-row"><span class="span-attr-key">trace_id</span>
                        <span class="span-attr-val">
                            <a class="trace-link" onclick="window.app.navigateToLogs('${this.escapeHtml(span.trace_id)}');return false;" href="#" title="View all logs for this trace">${this.escapeHtml(span.trace_id)}</a>
                        </span>
                    </div>
                    ${parent ? `<div class="span-attr-row"><span class="span-attr-key">parent</span><span class="span-attr-val">${this.escapeHtml(parent.name)}</span></div>` : ''}
                    ${children.length > 0 ? `<div class="span-attr-row" style="grid-column:1/-1"><span class="span-attr-key">children</span><span class="span-attr-val">${children.map(c => this.escapeHtml(c.name)).join(', ')}</span></div>` : ''}
                </div>
            </div>

            ${genaiInfo ? `<div class="span-detail-section">${this.renderGenAiInfo(genaiInfo)}</div>` : ''}

            ${(() => {
                const sectionsHtml = this.renderGenAiSections(span.attributes || {});
                return sectionsHtml ? `<div class="span-detail-section">${sectionsHtml}</div>` : '';
            })()}

            ${(() => {
                const agentHtml = this.renderAgentFrameworkSections(span.attributes || {});
                return agentHtml ? `<div class="span-detail-section">${agentHtml}</div>` : '';
            })()}

            ${(() => {
                // Exclude keys rendered by GenAI or agent-framework sections
                // above, so the generic list doesn't duplicate them.
                const nonGenAi = attrEntries.filter(
                    ([k]) => !k.startsWith('gen_ai.') && !this._isAgentFrameworkKey(k),
                );
                if (nonGenAi.length === 0) return '';
                return `
                <div class="span-detail-section">
                    <h5>Attributes (${nonGenAi.length})</h5>
                    <div class="span-attrs-grid">
                        ${nonGenAi.map(([k, v]) => {
                            const isLong = String(v).length > 80;
                            if (k === 'session.id') {
                                const sv = this.escapeHtml(String(v));
                                return `<div class="span-attr-row" style="grid-column:1/-1">
                                    <span class="span-attr-key">session.id</span>
                                    <span class="span-attr-val">
                                        <a class="trace-link" onclick="window.app.navigateToTracesBySession('${sv}');return false;" href="#">${sv}</a>
                                        <button class="btn btn-secondary btn-sm" style="margin-left:0.5rem;padding:0.15rem 0.5rem;font-size:0.78rem;" onclick="window.app.views.traces.openSessionDiagnoseModal('${sv}');return false;">Session Report</button>
                                    </span>
                                </div>`;
                            }
                            return `<div class="span-attr-row${isLong ? ' ' : ''}" ${isLong ? 'style="grid-column:1/-1"' : ''}>
                                <span class="span-attr-key">${this.escapeHtml(k)}</span>
                                <span class="span-attr-val${isLong ? ' long' : ''}">${this.escapeHtml(String(v))}</span>
                            </div>`;
                        }).join('')}
                    </div>
                </div>`;
            })()}

            ${span.events && span.events.length > 0 ? `
                <div class="span-detail-section">
                    <h5>Events (${span.events.length})</h5>
                    <div class="span-events-timeline">${this.renderSpanEvents(span.events, span.start_time)}</div>
                </div>
            ` : ''}

            ${this.renderLlmMessagesFromAttributes(span.attributes || {})}
        `;
}

/**
 * Drag-to-resize the span detail panel
 */
function attachDragResize(panel, handle) {
    let startY, startH;
    handle.addEventListener('mousedown', e => {
        startY = e.clientY;
        startH = panel.offsetHeight;
        handle.classList.add('dragging');
        const onMove = e => {
            const delta = startY - e.clientY; // drag up = taller
            panel.style.height = Math.max(120, Math.min(window.innerHeight * 0.85, startH + delta)) + 'px';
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

/**
 * Open span details in a full-screen modal overlay
 */
function openSpanModal(span, trace, context) {
    const { kindLabel, hasError } = context;
    this._openModal({
        id: 'span-modal',
        headerHtml: `
            <div style="display:flex;align-items:center;justify-content:space-between;padding:1rem 1.25rem;border-bottom:1px solid var(--border-color);flex-shrink:0;">
                <h3 style="font-size:1rem;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;" title="${this.escapeHtml(span.name)}">
                    <span class="span-kind">${this.escapeHtml(kindLabel)}</span>
                    ${this.escapeHtml(span.name)}
                    <span class="${hasError ? 'status-error' : 'status-ok'}" style="font-size:0.85rem;font-weight:400;margin-left:0.5rem;">${hasError ? '⚠ ERROR' : '✓ OK'}</span>
                </h3>
                <button id="close-span-modal" class="btn btn-secondary btn-sm" style="flex-shrink:0;">× Close</button>
            </div>`,
        bodyHtml: `
            <div style="flex:1;overflow-y:auto;padding:1.25rem;">
                ${this.buildSpanDetailHTML(span, trace, context)}
            </div>
        `,
    });
}

/**
 * Render span events as a timeline
 */
function renderSpanEvents(events, spanStartTime) {
    return events.map(event => {
        const eventTime = startTimeFromNs(event.timestamp);
        const offsetMs = ((event.timestamp - spanStartTime) / 1000000).toFixed(2);

        const chatMatch = event.name && event.name.match(/^gen_ai\.(user|assistant|system|tool)\.message$/);
        const isChoice = event.name === 'gen_ai.choice';
        if (chatMatch || isChoice) {
            const role = chatMatch ? chatMatch[1] : 'choice';
            const attrs = event.attributes || {};
            let content = attrs.content ?? attrs['gen_ai.event.content'] ?? attrs.message;
            if (content === undefined || content === null) {
                content = JSON.stringify(attrs, null, 2);
            }
            const contentStr = typeof content === 'string' ? content : JSON.stringify(content, null, 2);
            return `
                    <div class="chat-bubble chat-bubble-${role}">
                        <div class="chat-bubble-header">
                            <span class="chat-bubble-role">${this.escapeHtml(role)}</span>
                            <span class="chat-bubble-time">${formatTs(eventTime)} (+${offsetMs}ms)</span>
                        </div>
                        <div class="chat-bubble-content">${this.escapeHtml(contentStr)}</div>
                    </div>
                `;
        }

        return `
                <div class="span-event">
                    <div class="span-event-header">
                        <span class="span-event-name">${this.escapeHtml(event.name)}</span>
                        <span class="span-event-time">${formatTs(eventTime)} (+${offsetMs}ms)</span>
                    </div>
                    ${Object.keys(event.attributes || {}).length > 0 ? `
                        <div class="span-event-attributes">
                            ${Object.entries(event.attributes).map(([key, value]) => `
                                <div class="attribute-item">
                                    <span class="attribute-key">${this.escapeHtml(key)}:</span>
                                    <span class="attribute-value">${this.escapeHtml(String(value))}</span>
                                </div>
                            `).join('')}
                        </div>
                    ` : ''}
                </div>
            `;
    }).join('');
}

export {
    showSpanDetail,
    buildSpanDetailHTML,
    attachDragResize,
    openSpanModal,
    renderSpanEvents,
};
