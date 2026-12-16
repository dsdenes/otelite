// Prototype composition for TracesView: wires the feature-module methods.

import {
    attachEventListeners,
    _syncDateInputs,
    _prefillDateInputsFromTraces,
    _toDatetimeLocal,
    _parseDatetimeInput,
    _onDateInputChange,
    attachHorizontalDragResize,
} from './traces_events.js';
import {
    loadResourceKeys,
    loadTraces,
    renderTraces,
    _updateSessionBanner,
    renderTraceEntry,
    toggleAutoRefresh,
    exportTraces,
    previousPage,
    nextPage,
    updatePagination,
    showError,
} from './traces_list.js';
import {
    applyFilters,
    clearFilters,
    _addAttrFilter,
    _renderAttrChips,
    _updateAttrKeyDatalist,
    _updateObservedModels,
    _updateObservedSpanKinds,
    _matchesAttrFilters,
} from './traces_filters.js';
import {
    selectTrace,
    _focusSpanRow,
    renderTraceDetail,
    buildSpanTree,
} from './traces_detail.js';
import {
    collectAllNonLeafIds,
    _gatherDescendantIds,
    _buildSpanNodeMap,
    _applyCollapseState,
    attachSpanClickHandlers,
} from './traces_collapse.js';
import {
    spanKindClass,
    collectParentIds,
    countDescendants,
    buildGenAiWaterfallBadge,
    renderSpanTree,
} from './traces_span_tree.js';
import {
    renderAgentFrameworkSections,
    _isAgentFrameworkKey,
    renderGenAiSections,
    extractGenAiInfo,
    parseFinishReasons,
    renderGenAiInfo,
    getSystemDisplayName,
    formatTokenUsage,
} from './traces_genai_render.js';
import {
    renderAttributeValue,
    tryFormatJsonString,
    describeJsonValue,
    syntaxHighlightJson,
    renderLlmMessagesFromAttributes,
} from './traces_attribute_render.js';
import {
    showSpanDetail,
    buildSpanDetailHTML,
    attachDragResize,
    openSpanModal,
    renderSpanEvents,
} from './traces_span_detail.js';
import { openModal } from './traces_modal.js';
import { openSessionDiagnoseModal } from './session_report.js';
import { _renderSessionContext } from './session_context.js';
import { _renderSessionDiagnose } from './session_diagnose.js';

function installTracesViewMethods(TracesView) {
    Object.assign(TracesView.prototype, {
        attachEventListeners,
        _syncDateInputs,
        _prefillDateInputsFromTraces,
        _toDatetimeLocal,
        _parseDatetimeInput,
        _onDateInputChange,
        attachHorizontalDragResize,
        loadResourceKeys,
        loadTraces,
        renderTraces,
        _updateSessionBanner,
        renderTraceEntry,
        toggleAutoRefresh,
        exportTraces,
        previousPage,
        nextPage,
        updatePagination,
        showError,
        applyFilters,
        clearFilters,
        _addAttrFilter,
        _renderAttrChips,
        _updateAttrKeyDatalist,
        _updateObservedModels,
        _updateObservedSpanKinds,
        _matchesAttrFilters,
        selectTrace,
        _focusSpanRow,
        renderTraceDetail,
        buildSpanTree,
        collectAllNonLeafIds,
        _gatherDescendantIds,
        _buildSpanNodeMap,
        _applyCollapseState,
        attachSpanClickHandlers,
        spanKindClass,
        collectParentIds,
        countDescendants,
        buildGenAiWaterfallBadge,
        renderSpanTree,
        renderAgentFrameworkSections,
        _isAgentFrameworkKey,
        renderGenAiSections,
        extractGenAiInfo,
        parseFinishReasons,
        renderGenAiInfo,
        getSystemDisplayName,
        formatTokenUsage,
        renderAttributeValue,
        tryFormatJsonString,
        describeJsonValue,
        syntaxHighlightJson,
        showSpanDetail,
        buildSpanDetailHTML,
        renderLlmMessagesFromAttributes,
        attachDragResize,
        openSpanModal,
        renderSpanEvents,
        _openModal: openModal,
        openSessionDiagnoseModal,
        _renderSessionContext,
        _renderSessionDiagnose,
    });
}

export { installTracesViewMethods };
