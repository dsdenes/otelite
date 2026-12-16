// Shared formatting helpers for the Traces view and its session report.
//
// Pure functions: no DOM and no imports, so node parity tests can import
// this module directly.

function formatTs(date) {
    const p = n => String(n).padStart(2, '0');
    const ms = String(date.getMilliseconds()).padStart(3, '0');
    return `${date.getFullYear()}-${p(date.getMonth()+1)}-${p(date.getDate())} ` +
           `${p(date.getHours())}:${p(date.getMinutes())}:${p(date.getSeconds())}.${ms}`;
}

function startTimeFromNs(timestampNs) {
    return new Date(timestampNs / 1_000_000);
}

function formatSpanDurationMs(durationNs) {
    return (durationNs / 1_000_000).toFixed(2);
}

function formatTraceEntryDuration(durationNs) {
    const durationMs = durationNs / 1_000_000;
    return durationMs >= 60000
        ? `${Math.floor(durationMs/60000)}m${String(Math.floor((durationMs%60000)/1000)).padStart(2,'0')}s`
        : `${durationMs.toFixed(0)}ms`;
}

function formatTokenCount(n) {
    return n == null ? '—' : n >= 1_000_000 ? `${(n/1_000_000).toFixed(1)}M` : n >= 1000 ? `${(n/1000).toFixed(1)}K` : String(n);
}

function formatDurationMs(ms) {
    return ms >= 60000 ? `${Math.floor(ms/60000)}m${String(Math.floor((ms%60000)/1000)).padStart(2,'0')}s` : `${(ms/1000).toFixed(1)}s`;
}

function formatNsClock(ts) {
    return new Date(ts / 1e6).toLocaleTimeString([], { hour12: false }) +
        '.' + String(Math.floor(ts / 1000) % 1000).padStart(3, '0');
}

function formatNsDuration(ns) {
    return ns >= 1_000_000 ? `${(ns / 1e6).toFixed(2)}s` : `${Math.round(ns / 1000)}ms`;
}

function formatTtftSeconds(v) {
    return v == null ? '—' : `${v.toFixed(1)}s`;
}

export {
    formatTs,
    startTimeFromNs,
    formatSpanDurationMs,
    formatTraceEntryDuration,
    formatTokenCount,
    formatDurationMs,
    formatNsClock,
    formatNsDuration,
    formatTtftSeconds,
};
