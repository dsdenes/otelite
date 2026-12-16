// Parity tests for the Traces view helper modules extracted from traces.js.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
    formatTs,
    startTimeFromNs,
    formatSpanDurationMs,
    formatTraceEntryDuration,
    formatTokenCount,
    formatDurationMs,
    formatNsDuration,
    formatTtftSeconds,
} from '../../static/js/traces_format.js';
import { _renderSessionDiagnose } from '../../static/js/session_diagnose.js';
import { _renderSessionContext } from '../../static/js/session_context.js';
import { openModal } from '../../static/js/traces_modal.js';

test('traces formatters produce the view\'s exact display strings', () => {
    assert.equal(formatTs(new Date(2026, 0, 2, 3, 4, 5, 6)), '2026-01-02 03:04:05.006');
    assert.equal(startTimeFromNs(1_700_000_000_000_000_000).getTime(), 1_700_000_000_000);
    assert.equal(formatSpanDurationMs(1_234_567_890), '1234.57');
    assert.equal(formatTraceEntryDuration(150_000_000), '150ms');
    assert.equal(formatTraceEntryDuration(65_000_000_000), '1m05s');
    assert.equal(formatTokenCount(null), '—');
    assert.equal(formatTokenCount(999), '999');
    assert.equal(formatTokenCount(1500), '1.5K');
    assert.equal(formatTokenCount(2_000_000), '2.0M');
    assert.equal(formatDurationMs(500), '0.5s');
    assert.equal(formatDurationMs(65_500), '1m05s');
    assert.equal(formatNsDuration(500_000), '500ms');
    assert.equal(formatNsDuration(2_000_000), '2.00s');
    assert.equal(formatTtftSeconds(null), '—');
    assert.equal(formatTtftSeconds(1.24), '1.2s');
});

test('session report renders summary chips, findings, and escalation info', () => {
    const view = { escapeHtml: s => String(s).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;') };
    const data = {
        session_id: 'sess-1',
        models: ['gpt-4o'],
        total_interactions: 2,
        start_time: '2026-01-01 00:00:00',
        end_time: '2026-01-01 00:01:00',
        error_count: 1,
        stall_count: 1,
        interactions: [
            {
                index: 1, time: '00:00:01', duration_ms: 65000, input_tokens: 1200,
                output_tokens: 60000, cache_creation_tokens: 60000, cache_read_tokens: 0,
                ttft_secs: 1.24, is_error: false, is_stall: true, trace_id: 'abc1234567890',
                response_id: 'resp-1', prompt_id: 'prompt-1', body_length: 12000,
            },
            {
                index: 2, time: '00:00:30', duration_ms: 300, input_tokens: 1000,
                output_tokens: 20, cache_creation_tokens: 0, cache_read_tokens: 1000,
                ttft_secs: null, is_error: true, is_stall: false, trace_id: 'def1234567890',
                response_id: 'resp-1', prompt_id: 'prompt-1', body_length: 12000,
            },
        ],
        context_growth: { first_tokens: 500, last_tokens: 1500, interaction_count: 2, peak_tokens: 1600 },
    };
    const html = _renderSessionDiagnose.call(view, data);
    assert.match(html, /Session ID<\/div>/);
    assert.match(html, /<code style="word-break:break-all;">sess-1<\/code>/);
    assert.match(html, /Total LLM time<\/div><\/div>/);
    assert.match(html, /<div class="sd-chip-val">1m05s<\/div><div class="sd-chip-lbl">p95 turn<\/div>/);
    assert.match(html, /Turns >30s<\/div>/);
    assert.match(html, /Cold starts<\/div>/);
    assert.match(html, /<div class="sd-chip-val">60.0K<\/div><div class="sd-chip-lbl">Total output tok<\/div>/);
    assert.match(html, /cold-start turn rebuilt full context/);
    assert.match(html, /Slow turns are generating 60.0K output tokens total/);
    assert.match(html, /Interaction #1: 1m05s duration, ~1.2K tokens/);
    assert.match(html, /<strong>500s<\/strong>/);
    assert.match(html, /Body size:&nbsp;&nbsp;&nbsp;&nbsp; 12,000 bytes \(~3K tokens\)/);
    assert.match(html, /Escalation info/);
});

test('session context renders the span/log/metric cohort and cross-links', () => {
    const view = { escapeHtml: s => String(s).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;') };
    const ctx = {
        session: { agent: 'claude', project_id: 'proj', span_coverage: 'full' },
        spans: [{ start_time: 1_700_000_000_000_000_000, name: 'root', model: 'gpt-4o', duration_ns: 2_000_000 }],
        spans_total: 1,
        logs: [{ timestamp: 1_700_000_000_000_000_000, severity: 'ERROR boom', body: 'bad' }],
        logs_total: 1,
        metrics: [{ name: 'opencode.tokens', count: 2, sum: 12.34, max: 7.89 }],
        timeline: [{ ts: 1_700_000_000_000_000_000, kind: 'span', label: 'root' }],
    };
    const html = _renderSessionContext.call(view, 'sess-1', ctx);
    assert.match(html, /Session context — agent: claude/);
    assert.match(html, /project: proj/);
    assert.match(html, /span coverage: full/);
    assert.match(html, /Spans \(1 of 1\)/);
    assert.match(html, /Logs \(1 of 1\)/);
    assert.match(html, /2\.00s/);
    assert.match(html, /<div class="sd-chip-val">tokens<\/div>/);
    assert.match(html, /sum 12\.3 · max 7\.9/);
    assert.match(html, /Timeline \(first 1\)/);
    assert.match(html, /navigateToTracesBySession\('sess-1'\)/);
    assert.match(html, /navigateToLogsBySession\('sess-1'\)/);
    assert.equal(_renderSessionContext.call(view, 'sess-1', null), '');
});

function fakeDocument() {
    class Element {
        constructor(tagName) {
            this.tagName = tagName;
            this.children = [];
            this.parentNode = null;
            this.style = {};
            this._listeners = {};
            this._innerHTML = '';
            this.removed = false;
        }
        set innerHTML(value) { this._innerHTML = value; }
        get innerHTML() { return this._innerHTML; }
        appendChild(child) {
            child.parentNode = this;
            this.children.push(child);
            return child;
        }
        remove() {
            this.removed = true;
            if (this.parentNode) {
                this.parentNode.children = this.parentNode.children.filter(c => c !== this);
                this.parentNode = null;
            }
        }
        addEventListener(type, fn) {
            (this._listeners[type] ||= []).push(fn);
        }
        dispatch(type, event = {}) {
            for (const fn of this._listeners[type] || []) fn(event);
        }
        querySelector(selector) {
            if (selector !== 'button') return null;
            if (!this._closeButton) {
                this._closeButton = new Element('button');
                this._closeButton.parentNode = this;
            }
            return this._closeButton;
        }
    }
    const body = new Element('body');
    function walk(el, out = []) {
        for (const child of el.children) {
            out.push(child);
            walk(child, out);
        }
        return out;
    }
    return {
        body,
        createElement: tag => new Element(tag),
        getElementById: id => walk(body).find(el => el.id === id) || null,
    };
}

test('openModal replaces an existing overlay and wires close and backdrop removal', () => {
    const previous = globalThis.document;
    const doc = fakeDocument();
    globalThis.document = doc;
    try {
        const stale = doc.createElement('div');
        stale.id = 'test-modal';
        doc.body.appendChild(stale);
        const headerHtml = '<header><button id="close-test">× Close</button></header>';
        const bodyHtml = '<div id="test-modal-body">Loading…</div>';
        const modal = openModal({ id: 'test-modal', headerHtml, bodyHtml });
        assert.equal(stale.removed, true);
        assert.equal(doc.getElementById('test-modal'), modal);
        assert.equal(modal.children.length, 1);
        const box = modal.children[0];
        assert.match(box.style.cssText, /max-width: 1100px/);
        assert.equal(box.innerHTML, headerHtml + bodyHtml);

        modal.dispatch('click', { target: box });
        assert.equal(doc.getElementById('test-modal'), modal, 'child clicks must not dismiss');
        modal.dispatch('click', { target: modal });
        assert.equal(doc.getElementById('test-modal'), null, 'backdrop clicks must dismiss');

        const second = openModal({ id: 'test-modal', headerHtml, bodyHtml });
        const secondBox = second.children[0];
        secondBox._closeButton.dispatch('click');
        assert.equal(doc.getElementById('test-modal'), null, 'close buttons must dismiss');
    } finally {
        if (previous === undefined) delete globalThis.document;
        else globalThis.document = previous;
    }
});
