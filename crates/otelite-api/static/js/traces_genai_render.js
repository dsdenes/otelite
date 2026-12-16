// GenAI and agent-framework attribute extraction and rendering.

/**
 * Render framework-specific "Agent orchestration" sections for spans that
 * carry attributes from agentic frameworks.
 *
 * The framework vocabulary (which prefixes/keys/markers belong to each
 * framework) is defined server-side in `otelite_core::agent_frameworks` and
 * fetched via `/api/genai/agent_framework_defs`. This keeps the
 * definitions in one place — the CLI/TUI use the same Rust source directly.
 *
 * Presence-gated: if none of a framework's markers (or prefix-matching
 * keys) are present, the section is omitted.
 */
function renderAgentFrameworkSections(attributes) {
    if (!attributes) return '';
    const defs = this.agentFrameworkDefs;
    if (!Array.isArray(defs) || defs.length === 0) return '';

    const attrKeys = Object.keys(attributes);

    const matchesKey = (fw, key) =>
        (fw.prefixes || []).some(p => key.startsWith(p)) ||
        (fw.literal_keys || []).includes(key);

    const isPresent = fw => {
        let prefixHit = false;
        for (const k of attrKeys) {
            if ((fw.marker_keys || []).includes(k)) return true;
            if ((fw.prefixes || []).some(p => k.startsWith(p))) prefixHit = true;
        }
        return prefixHit;
    };

    const renderRow = (k, v) =>
        `<div class="genai-section-row"><span class="genai-section-key">${this.escapeHtml(
            k,
        )}</span><span class="genai-section-val">${this.escapeHtml(String(v))}</span></div>`;

    const cards = defs
        .map(fw => {
            if (!isPresent(fw)) return '';
            const entries = Object.entries(attributes).filter(([k]) => matchesKey(fw, k));
            if (entries.length === 0) return '';
            return `<div class="genai-section"><h6>${this.escapeHtml(fw.name)} orchestration</h6><div class="genai-section-grid">${entries
                .map(([k, v]) => renderRow(k, v))
                .join('')}</div></div>`;
        })
        .filter(Boolean);

    return cards.join('');
}

/** Has any recognized agent-framework attribute — used to filter the
 *  generic attribute list so framework-grouped keys don't appear twice. */
function _isAgentFrameworkKey(key) {
    const defs = this.agentFrameworkDefs;
    if (!Array.isArray(defs)) return false;
    return defs.some(
        fw =>
            (fw.prefixes || []).some(p => key.startsWith(p)) ||
            (fw.literal_keys || []).includes(key),
    );
}

function renderGenAiSections(attributes) {
    if (!attributes) return '';
    const hasGenAi = Object.keys(attributes).some(k => k.startsWith('gen_ai.'));
    if (!hasGenAi) return '';

    const pick = (prefix, exclude = []) => Object.entries(attributes)
        .filter(([k]) => k.startsWith(prefix) && !exclude.some(e => k.startsWith(e)))
        .map(([k, v]) => [k.slice(prefix.length), v]);

    const sections = [
        { title: 'Request', prefix: 'gen_ai.request.' },
        { title: 'Response', prefix: 'gen_ai.response.' },
        { title: 'Usage', prefix: 'gen_ai.usage.' },
        { title: 'Tool', prefix: 'gen_ai.tool.' },
        { title: 'Agent', prefix: 'gen_ai.agent.' },
    ];

    const renderRow = (k, v) => {
        // Intercept conversation id to add clickable link
        if (k === 'conversation.id') {
            return `<div class="genai-section-row"><span class="genai-section-key">${this.escapeHtml(k)}</span><span class="genai-section-val"><a class="trace-link" onclick="window.app.navigateToTracesByConversation('${this.escapeHtml(String(v))}');return false;" href="#">${this.escapeHtml(String(v))}</a></span></div>`;
        }
        return `<div class="genai-section-row"><span class="genai-section-key">${this.escapeHtml(k)}</span><span class="genai-section-val">${this.escapeHtml(String(v))}</span></div>`;
    };

    const sectionsHtml = sections.map(s => {
        const entries = pick(s.prefix);
        if (entries.length === 0) return '';
        return `<div class="genai-section"><h6>GenAI ${s.title}</h6><div class="genai-section-grid">${entries.map(([k, v]) => renderRow(k, v)).join('')}</div></div>`;
    }).join('');

    // Standalone top-level gen_ai.* keys (operation.name, provider.name, system, conversation.id, agent.id)
    const op = attributes['gen_ai.operation.name'];
    const system = attributes['gen_ai.provider.name'] || attributes['gen_ai.system'];
    const conv = attributes['gen_ai.conversation.id'];
    const agentId = attributes['gen_ai.agent.id'];
    const standalone = [];
    if (op) standalone.push(['operation', op]);
    if (system) standalone.push(['system', system]);
    if (conv) standalone.push(['conversation.id', conv]);
    if (agentId && !Object.keys(attributes).some(k => k.startsWith('gen_ai.agent.'))) {
        // only add here if not covered by the Agent section
        standalone.push(['agent.id', agentId]);
    }
    const standaloneHtml = standalone.length > 0
        ? `<div class="genai-section"><h6>GenAI</h6><div class="genai-section-grid">${standalone.map(([k, v]) => renderRow(k, v)).join('')}</div></div>`
        : '';

    return standaloneHtml + sectionsHtml;
}

/**
 * Extract GenAI/LLM information from span attributes
 */
function extractGenAiInfo(attributes) {
    // Check if any gen_ai.* attributes exist
    const hasGenAi = Object.keys(attributes).some(key => key.startsWith('gen_ai.'));
    if (!hasGenAi) {
        return null;
    }

    const info = {
        sessionId: attributes['session.id'] || null,
        system: attributes['gen_ai.provider.name'] || attributes['gen_ai.system'],
        model: attributes['gen_ai.request.model'],
        responseModel: attributes['gen_ai.response.model'] || null,
        operation: attributes['gen_ai.operation.name'],
        inputTokens: attributes['gen_ai.usage.input_tokens'] ? parseInt(attributes['gen_ai.usage.input_tokens']) : null,
        outputTokens: attributes['gen_ai.usage.output_tokens'] ? parseInt(attributes['gen_ai.usage.output_tokens']) : null,
        totalTokens: attributes['gen_ai.usage.total_tokens'] ? parseInt(attributes['gen_ai.usage.total_tokens']) : null,
        cacheCreationTokens: attributes['gen_ai.usage.cache_creation.input_tokens'] ? parseInt(attributes['gen_ai.usage.cache_creation.input_tokens']) : null,
        cacheReadTokens: attributes['gen_ai.usage.cache_read.input_tokens'] ? parseInt(attributes['gen_ai.usage.cache_read.input_tokens']) : null,
        temperature: attributes['gen_ai.request.temperature'] ? parseFloat(attributes['gen_ai.request.temperature']) : null,
        maxTokens: attributes['gen_ai.request.max_tokens'] ? parseInt(attributes['gen_ai.request.max_tokens']) : null,
        finishReasons: this.parseFinishReasons(attributes['gen_ai.response.finish_reasons']),
        responseId: attributes['gen_ai.response.id'] || null,
        toolName: attributes['gen_ai.tool.name'] || null,
        toolCallId: attributes['gen_ai.tool.call.id'] || null,
        toolType: attributes['gen_ai.tool.type'] || null,
        topP: attributes['gen_ai.request.top_p'] ? parseFloat(attributes['gen_ai.request.top_p']) : null,
        seed: attributes['gen_ai.request.seed'] ? parseInt(attributes['gen_ai.request.seed']) : null,
        isToolCall: false
    };

    // Calculate total tokens if not provided
    if (!info.totalTokens && info.inputTokens && info.outputTokens) {
        info.totalTokens = info.inputTokens + info.outputTokens;
    }

    info.isToolCall = !!(info.operation === 'execute_tool' || info.toolName);

    return info;
}

/**
 * Parse finish reasons from string (JSON array or comma-separated)
 */
function parseFinishReasons(value) {
    if (!value) return [];

    try {
        // Try parsing as JSON array
        return JSON.parse(value);
    } catch {
        // Fall back to comma-separated
        return value.split(',').map(s => s.trim().replace(/^"|"$/g, '')).filter(s => s);
    }
}

/**
 * Render GenAI information card
 */
function renderGenAiInfo(info) {
    const systemName = this.getSystemDisplayName(info.system);
    const tokenUsage = this.formatTokenUsage(info);

    return `
            <div class="genai-info-card">
                <div class="genai-header">
                    <span class="genai-badge">🤖 GenAI/LLM</span>
                    ${systemName ? `<span class="genai-system">[${this.escapeHtml(systemName)}]</span>` : ''}
                    ${info.sessionId ? `<button class="btn btn-secondary btn-sm" style="margin-left:auto;padding:0.2rem 0.6rem;font-size:0.8rem;" onclick="window.app.views.traces.openSessionDiagnoseModal('${this.escapeHtml(info.sessionId)}');return false;">Session Report</button>` : ''}
                </div>
                <div class="genai-details">
                    ${info.model ? `<div class="genai-detail-item"><strong>Model:</strong> ${this.escapeHtml(info.model)}</div>` : ''}
                    ${info.responseModel && info.responseModel !== info.model ? `<div class="genai-detail-item"><strong>Actual model:</strong> ${this.escapeHtml(info.responseModel)}</div>` : ''}
                    ${info.operation ? `<div class="genai-detail-item"><strong>Operation:</strong> ${this.escapeHtml(info.operation)}</div>` : ''}
                    ${tokenUsage ? `<div class="genai-detail-item"><strong>Tokens:</strong> <span class="genai-tokens">${tokenUsage}</span></div>` : ''}
                    ${info.cacheCreationTokens ? `<div class="genai-detail-item"><strong>Cache creation:</strong> ${info.cacheCreationTokens.toLocaleString()}</div>` : ''}
                    ${info.cacheReadTokens ? `<div class="genai-detail-item"><strong>Cache read:</strong> ${info.cacheReadTokens.toLocaleString()}</div>` : ''}
                    ${info.temperature !== null ? `<div class="genai-detail-item"><strong>Temperature:</strong> ${info.temperature.toFixed(2)}</div>` : ''}
                    ${info.maxTokens ? `<div class="genai-detail-item"><strong>Max Tokens:</strong> ${info.maxTokens.toLocaleString()}</div>` : ''}
                    ${info.finishReasons.length > 0 ? `<div class="genai-detail-item"><strong>Finish Reasons:</strong> ${info.finishReasons.join(', ')}</div>` : ''}
                    ${info.responseId ? `<div class="genai-detail-item genai-debug"><strong>Response ID:</strong> <code>${this.escapeHtml(info.responseId)}</code></div>` : ''}
                    ${info.toolName ? `<div class="genai-detail-item"><strong>🔧 Tool:</strong> <span class="genai-tool-name">${this.escapeHtml(info.toolName)}</span></div>` : ''}
                    ${info.toolCallId ? `<div class="genai-detail-item genai-debug"><strong>Tool call ID:</strong> <code>${this.escapeHtml(info.toolCallId)}</code></div>` : ''}
                    ${info.topP !== null ? `<div class="genai-detail-item"><strong>Top-p:</strong> ${info.topP}</div>` : ''}
                    ${info.seed !== null ? `<div class="genai-detail-item"><strong>Seed:</strong> ${info.seed}</div>` : ''}
                </div>
            </div>
        `;
}

/**
 * Get display name for GenAI system
 */
function getSystemDisplayName(system) {
    if (!system) return null;

    const names = {
        'openai': 'OpenAI',
        'anthropic': 'Anthropic',
        'azure_openai': 'Azure OpenAI',
        'google': 'Google',
        'cohere': 'Cohere'
    };

    return names[system] || system.charAt(0).toUpperCase() + system.slice(1);
}

/**
 * Format token usage for display
 */
function formatTokenUsage(info) {
    if (info.inputTokens && info.outputTokens) {
        return `Input: ${info.inputTokens.toLocaleString()} | Output: ${info.outputTokens.toLocaleString()} | Total: ${info.totalTokens.toLocaleString()}`;
    } else if (info.totalTokens) {
        return `Total: ${info.totalTokens.toLocaleString()}`;
    }
    return null;
}

export {
    renderAgentFrameworkSections,
    _isAgentFrameworkKey,
    renderGenAiSections,
    extractGenAiInfo,
    parseFinishReasons,
    renderGenAiInfo,
    getSystemDisplayName,
    formatTokenUsage,
};
