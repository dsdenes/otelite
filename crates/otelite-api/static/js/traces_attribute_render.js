// Attribute value formatting, JSON highlighting, and chat transcript rendering.

function renderAttributeValue(value) {
    const formatted = this.tryFormatJsonString(value);
    if (formatted) {
        return `
                <div class="attribute-value attribute-value-json">
                    <span class="attribute-preview">${this.escapeHtml(formatted.preview)}</span>
                    <pre class="json-block"><code>${this.syntaxHighlightJson(formatted.pretty)}</code></pre>
                </div>
            `;
    }

    return `<span class="attribute-value">${this.escapeHtml(String(value))}</span>`;
}

function tryFormatJsonString(value) {
    if (typeof value !== 'string') {
        return null;
    }

    try {
        const parsed = JSON.parse(value);
        const pretty = JSON.stringify(parsed, null, 2);
        return {
            preview: this.describeJsonValue(parsed),
            pretty
        };
    } catch (_error) {
        return null;
    }
}

function describeJsonValue(value) {
    if (Array.isArray(value)) {
        return `[array, ${value.length} items]`;
    }

    if (value !== null && typeof value === 'object') {
        return `{object, ${Object.keys(value).length} keys}`;
    }

    return String(value);
}

function syntaxHighlightJson(json) {
    return this.escapeHtml(json)
        .replace(/(&quot;(?:\\.|[^"\\])*&quot;)(\s*:)?/g, (match, stringToken, colon) => {
            if (colon) {
                return `<span class="json-key">${stringToken}</span><span class="json-punctuation">:</span>`;
            }
            return `<span class="json-string">${stringToken}</span>`;
        })
        .replace(/\b(true|false)\b/g, '<span class="json-boolean">$1</span>')
        .replace(/\bnull\b/g, '<span class="json-null">null</span>')
        .replace(/(-?\b\d+(?:\.\d+)?(?:[eE][+-]?\d+)?\b)/g, '<span class="json-number">$1</span>');
}

/**
 * Render OpenInference-style llm.input_messages / llm.output_messages as chat bubbles.
 * The attributes may arrive as JSON-encoded strings or as arrays.
 */
function renderLlmMessagesFromAttributes(attributes) {
    if (!attributes) return '';
    const inRaw = attributes['llm.input_messages'];
    const outRaw = attributes['llm.output_messages'];
    if (inRaw == null && outRaw == null) return '';

    const parseList = (raw) => {
        if (raw == null) return [];
        if (Array.isArray(raw)) return raw;
        if (typeof raw === 'string') {
            try {
                const parsed = JSON.parse(raw);
                return Array.isArray(parsed) ? parsed : [];
            } catch { return []; }
        }
        return [];
    };

    const inputs = parseList(inRaw);
    const outputs = parseList(outRaw);
    if (inputs.length === 0 && outputs.length === 0) return '';

    const roleClass = (role) => {
        const r = String(role || '').toLowerCase();
        if (r === 'user' || r === 'assistant' || r === 'system' || r === 'tool') return r;
        return 'choice';
    };

    const renderBubble = (msg) => {
        const role = msg?.['message.role'] ?? msg?.role ?? 'unknown';
        const content = msg?.['message.content'] ?? msg?.content ?? '';
        const toolCalls = msg?.['message.tool_calls'] ?? msg?.tool_calls;
        const contentStr = typeof content === 'string' ? content : JSON.stringify(content, null, 2);
        let toolCallsHtml = '';
        if (Array.isArray(toolCalls) && toolCalls.length > 0) {
            const items = toolCalls.map(tc => {
                const name = tc?.['tool_call.function.name'] ?? tc?.function?.name ?? tc?.name ?? 'tool';
                const args = tc?.['tool_call.function.arguments'] ?? tc?.function?.arguments ?? tc?.arguments ?? '';
                const argsStr = typeof args === 'string' ? args : JSON.stringify(args, null, 2);
                return `<li><code>${this.escapeHtml(String(name))}</code><pre class="json-block"><code>${this.escapeHtml(argsStr)}</code></pre></li>`;
            }).join('');
            toolCallsHtml = `<div class="chat-bubble-toolcalls"><strong>Tool calls:</strong><ul>${items}</ul></div>`;
        }
        return `
                <div class="chat-bubble chat-bubble-${roleClass(role)}">
                    <div class="chat-bubble-header">
                        <span class="chat-bubble-role">${this.escapeHtml(String(role))}</span>
                    </div>
                    <div class="chat-bubble-content">${this.escapeHtml(contentStr)}</div>
                    ${toolCallsHtml}
                </div>
            `;
    };

    const inputHtml = inputs.map(renderBubble).join('');
    const outputHtml = outputs.map(renderBubble).join('');

    return `
            <div class="span-detail-section">
                <h5>Chat (from llm.*_messages)</h5>
                <div class="span-events-timeline">
                    ${inputHtml}${outputHtml}
                </div>
            </div>
        `;
}

export {
    renderAttributeValue,
    tryFormatJsonString,
    describeJsonValue,
    syntaxHighlightJson,
    renderLlmMessagesFromAttributes,
};
