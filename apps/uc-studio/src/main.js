import { directRunner } from "./direct-run.js";
import { captureEdit, reviewEdit } from "./chat-edit.js";
import { localChat } from "./local-chat.js";
import { firstRun, projectDefaults } from "./first-run.js";
import { bindTemplate, matchesCommand, setLabel, setupLanguage, translate as uiText } from "./i18n.js";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { setupPanes } from "./interface-zoom.js";
import { linterDialog } from "./linter-plugins.js";
import { generationChoice, generationDelays } from "./generation-preferences.js";
import { autocompletion, closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, isolateHistory, indentWithTab } from "@codemirror/commands";
import { bracketMatching, foldAll, foldGutter, foldKeymap, indentOnInput, indentUnit, syntaxTree, toggleFold, unfoldAll } from "@codemirror/language";
import { Compartment, EditorSelection, EditorState, StateEffect, StateField } from "@codemirror/state";
import { gotoLine, openSearchPanel } from "@codemirror/search";
import { editorSearch, openReplace } from "./editor-search.js";
import { recentProjects, recentDialog } from "./recent-projects.js";
import { importWizard } from "./migration.js";
import { describeBuild } from "./build-report.js";
import { outputPoller } from "./output-watch.js";
import { projectProblems, splitFrame } from "./live-preview.js";
import { sourcePoller, unavailableOnClose } from "./source-watch.js";
import { codeColors, highlightPreview, previewLanguage, previewTarget, previewNavigation } from "./preview-language.js";
import { dismissSignature, signatureHelp, plainDocs } from "./signature-help.js";
import { breadcrumbRenderer, sourceNavigation, sourceSnippets } from "./source-navigation.js";
import { minimap } from "./minimap.js";
import { showTypes, typeHints } from "./type-hints.js";
import { showSymbols, semanticHighlighting } from "./semantic-tokens.js";
import { lspOffset, prepareFix } from "./quick-fix.js";
import { applyFormatting } from "./format-source.js";
import { nativeOffset, toolchainDialog } from "./toolchains.js";
import { currentPreview, previewBase, previewFiles, syncPreviewTabs, validationInput, previewResult, livePlanChanges, previewTimer, splitDelay, previewWarning, validationQueue } from "./live-preview.js";
import { applyRelated, relatedConflict, relatedEdits, relatedHistory, renamePlan } from "./project-edits.js";
import { constructorEdits, modelDialog, modelInsertion } from "./model-edit.js";
import { architecture } from "./architecture.js";
import { ClosedTabs, bindSourceView, rememberSourceView, resumeSource } from "./tab-history.js";
import { adjacentProblem, offsetForColumn, problemPosition } from "./problem-navigation.js";
import { createSidePreview, destinationFile, preferredFile, revealLine, sourceLocation, targetFiles } from "./side-preview.js";
import {
  Decoration,
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  hoverTooltip,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { Channel, invoke } from "@tauri-apps/api/core";
import {openDebugger, closeDebugger} from "./debug-dialog.js";
import { batchReport, visibleTests } from "./test-batch.js";
import { historyDialog, saveRun } from "./test-history.js";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { editorAccess, insideStringOrComment, multipleCursors, ucLanguage } from "./uc-language.js";
import { createWindowCloseHandler } from "./window-close.js";
import { SourceDocument, otherSources, recoveryContentHash } from "./source-document.js";
import "./style.css";
import { setupAppearance } from "./appearance.js";

const root = document.querySelector("#app");
const MAX_RECOVERY_BUFFER_FILES = 128;
const MAX_RECOVERY_BUFFER_BYTES = 32 * 1024 * 1024;
const MAX_SOURCE_BUFFER_BYTES = 10 * 1024 * 1024;
const documents = new Map();
const closedTabs = new ClosedTabs();
let liveDiagnostics = null;
const logEntries = [];
const editorEditability = new Compartment();
const overview = new Compartment();
let showMinimap = true;
try { showMinimap = localStorage.getItem("uc-studio:minimap") !== "off"; } catch {}

function toggleMinimap() {
  if (!editorView) return;
  showMinimap = !showMinimap;
  editorView.dispatch({ effects: overview.reconfigure(showMinimap ? minimap(editorHost) : []) });
  try { localStorage.setItem("uc-studio:minimap", showMinimap ? "on" : "off"); } catch {}
  editorView.focus();
}
let project = null;
let editorTarget = null;
let editorTargetRoot = null;
let editorView = null;
let activeKey = null;
const navigation = sourceNavigation();
let pendingCreateLocation = null;
let pendingFileRename = null;
let pendingFileDelete = null;
let pendingRename = null;
let pendingCloseKey = null;
let pendingWorkspaceDecision = null;
let currentReferenceResults = null;
let actionBusy = false;
const enqueueLiveValidation = validationQueue(runLiveValidation);
const validationTimer = previewTimer(enqueueLiveValidation);
let splitWait = splitDelay(0, 0);
let validationSequence = 0;
let liveOutputs = null;
let previewState = "";
let previewError = null;
let typeHintsEnabled = true;
let currentHints = {};
let currentSymbols = {};
try { typeHintsEnabled = localStorage.getItem("uc-studio:type-hints") !== "off"; } catch {}

function typeHintEffect() {
  return showTypes.of(typeHintsEnabled ? currentHints[editorTarget] ?? [] : []);
}

function toggleTypeHints() {
  typeHintsEnabled = !typeHintsEnabled;
  try { localStorage.setItem("uc-studio:type-hints", typeHintsEnabled ? "on" : "off"); } catch {}
  editorView.dispatch({effects: typeHintEffect()});
  if (typeHintsEnabled) scheduleLiveValidation(documents.get(activeKey), 0);
  editorView.focus();
}

function dirtySource() {
  return [...documents.values()].find(entry => entry.kind === "source" && entry.dirty);
}

function previewLabel(entry) {
  if (previewState) return previewState;
  if (entry.unavailable) return "Preview unavailable";
  return liveOutputs ? "Live preview · unsaved" : "Generated preview · read only";
}

function displayedOutputs() {
  return previewFiles(project?.outputs ?? [], liveOutputs);
}

function refreshOutputTabs({ rebuildingPlan = false } = {}) {
  refreshGraph();
  const outputs = displayedOutputs();
  syncPreviewTabs(documents, outputs, activeKey, editorView);
  const active = documents.get(activeKey);
  if (active?.kind === "output") setLabel($("#dirty-indicator"), previewLabel(active));
  $(".target-tab").disabled = outputs.length === 0;
  $("#file-count").textContent = String(project.files.length + outputs.length);
  if (!rebuildingPlan) refreshLivePlan();
  renderSidePreview();
}
let recoveryTimer = null;
let recoveryWriteChain = Promise.resolve();
let recoveryPendingSnapshot = null;
let heldDrafts = null;
let recoveryWriteWarningShown = false;
let autoGenerateEnabled = false;
let autoGenerateDebounceMs = 1000;
let autoGenerateProjectRoot = null;
let autoGenerationTimer = null;
let autoGenerationSequence = 0;
let autoGenerationPending = false;
let autoGenerationDeadline = 0;
let autoGenerationInFlight = false;
let logSequence = 0;
let logAutoScroll = true;
let logPersistenceChain = Promise.resolve();
let logPersistenceAvailable = true;
let gitStatusSnapshot = null;
let gitStatusError = null;
let gitStatusLoading = false;
let gitCommitReview = null;
let gitBranchesSnapshot = null;
let gitBranchesError = null;
let gitBranchesLoading = false;
let pendingGitBranchDelete = null;
let gitTagsSnapshot = null;
let gitTagsError = null;
let gitTagsLoading = false;
let gitStashesSnapshot = null;
let gitStashesError = null;
let gitStashesLoading = false;
let pendingGitStashDrop = null;
let sourceHistoryController = null;
let sourceHistoryControllerPromise = null;
let agentProposalPath = null;
let agentPreviewResult = null;
let agentAcceptedPaths = new Set();
let agentReviewError = null;
let agentReviewNotice = null;
let agentAuditResult = null;
let agentAuditError = null;
let agentAuditLoading = false;
let workspaceSessionTimer = null;
let workspaceSessionSaveChain = Promise.resolve();
let restoringOpenFiles = false;
let quickOpenMatches = [];
let quickOpenIndex = 0;
let projectSearchMatches = [];
let projectSearchIndex = 0;
let projectSearchSequence = 0;
let projectSearchLastQuery = "";
let commandPaletteMatches = [];
let commandPaletteIndex = 0;
const collapsedTreeFolders = new Set();

const { openAppearance, zoom } = setupAppearance(
  factor => getCurrentWebview().setZoom(factor),
  message => showToast(message, "warning"),
);
window.addEventListener("ucs-appearance", () => {
  for (const host of document.querySelectorAll(".cm-content")) EditorView.findFromDOM(host)?.requestMeasure();
});
root.innerHTML = `
  <div class="app-shell">
    <header class="topbar">
      <div class="brand-lockup"><span class="brand-mark">U</span><div><strong>UC Studio</strong><small>LeafyPaw Unified Code</small></div></div>
      <div class="project-identity"><span class="status-dot"></span><span id="project-name">No project open</span><span id="project-root" class="muted"></span></div>
      <div class="top-actions">
        <select id="ui-language" aria-label="Language" title="Language"><option value="en" lang="en">English</option><option value="de" lang="de">Deutsch</option></select>
        <button id="appearance-button" class="button button-quiet" type="button" aria-haspopup="dialog">Appearance</button>
        <button id="toolchains" class="button button-quiet" type="button">Toolchains</button>
        <button type="button" id="recent-projects" class="button button-quiet" title="Recent projects" aria-haspopup="dialog">Recent</button>
        <button id="open-project" class="button button-quiet">Open project</button>
        <button id="new-project" class="button button-secondary">New project</button>
      </div>
    </header>
    <nav class="toolbar" aria-label="Project actions">
      <div class="toolbar-group">
        <button id="save-file" class="icon-button" title="Save source" aria-label="Save source">Save</button>
        <button id="source-history" class="button button-quiet" type="button" title="Review saved local versions of the active UC file" disabled>File history</button>
        <button id="rename-file" class="button button-quiet" title="Rename or move the active UC file">Rename file</button>
        <button id="delete-file" class="button button-danger" title="Delete the active UC source file">Delete file</button>
        <button id="rename-symbol" class="button button-quiet" title="Rename symbol (F2)">Rename</button>
        <button id="find-references" class="button button-quiet" title="Find references (Shift+F12)">References</button>
        <button id="find-in-files" class="button button-quiet" title="Find text in project sources (Ctrl/Cmd+Shift+F)" aria-keyshortcuts="Control+Shift+f Meta+Shift+f">Find in files</button>
        <span class="toolbar-divider"></span>
        <button id="run-uc" class="button button-secondary" aria-haspopup="dialog" disabled>Run UC…</button>
        <button id="preview-project" class="button button-quiet">Preview generation</button>
        <button id="build-project" class="button button-primary">Generate files</button>
        <label class="auto-generate-control" title="Save valid source changes and generate owned files after the selected pause."><input id="auto-generate" type="checkbox" disabled /><span>Auto Generate</span></label>
        <select id="auto-generate-debounce" class="auto-generate-delay" aria-label="Auto Generate delay" title="Wait this long after the last edit before generating; live diagnostics remain responsive" disabled><option value="500">0.5 s</option><option value="1000" selected>1 s</option><option value="2000">2 s</option><option value="3000">3 s</option></select>
        <button id="command-palette" class="button button-quiet" title="Command palette (Ctrl/Cmd+Shift+P)" aria-keyshortcuts="Control+Shift+p Meta+Shift+p">Commands</button>
      </div>
      <div class="toolbar-status" id="toolbar-status">Open a project to begin</div>
    </nav>
    <nav class="pane-switch" aria-label="Workspace panels">
      <button type="button" data-pane="files">Files</button>
      <button type="button" data-pane="editor">Editor</button>
      <button type="button" data-pane="plan">Plan</button>
      <button type="button" data-pane="tools">Tools</button>
    </nav>
    <div class="workspace">
      <aside class="explorer panel" aria-label="Project explorer">
        <div class="panel-heading"><span>Explorer</span><div class="explorer-heading-actions"><button id="quick-open" class="explorer-action" type="button" title="Quick open (Ctrl/Cmd+P)" aria-label="Quick open file" aria-keyshortcuts="Control+p Meta+p">⌕</button><button id="new-source" class="explorer-action" type="button" title="New UC source file" aria-label="New UC source file">+</button><span id="file-count" class="count-badge">0</span></div></div>
        <div id="project-tree" class="tree-content"><div class="empty-state">Choose a UC project folder to see its source and generated files.</div></div>
      </aside>
      <main class="editor-workspace">
        <div class="language-tabs" id="language-tabs" aria-label="Language tabs">
          <button class="language-tab selected" data-language="uc">UC</button>
          <button class="language-tab target-tab" data-language="target" disabled>Target</button>
          <button id="split-live" type="button" aria-controls="side-preview" aria-pressed="false" title="Show live generated code beside UC" disabled>Live split</button>
          <select id="workspace-target" class="target-label" aria-label="Editor target" title="Target context for navigation, hover, references, rename, and completion" disabled></select>
        </div>
        <div id="file-tabs" class="file-tabs" role="tablist" aria-label="Open files"></div>
        <div class="editor-titlebar"><nav id="active-path" aria-label="Editor breadcrumbs">Welcome</nav><span id="dirty-indicator"></span><button id="save-copy" hidden>Save copy</button><button id="review-disk" hidden>Review disk change</button><button id="find-in-editor" title="Find in current file (Ctrl/Cmd+F)" aria-keyshortcuts="Control+f Meta+f">Find</button></div>
        <div id="preview-warning" role="status" hidden>
          <strong></strong><span></span><button type="button">Go to error</button>
        </div>
        <div class="editor-panes">
        <div id="editor-host" class="editor-host">
          <div class="welcome-screen">
            <div class="welcome-kicker">ONE LANGUAGE. EVERY TARGET.</div>
            <h1>Build with UC.</h1>
            <p>Open a local UC project to edit source, inspect diagnostics, and preview generated files.</p>
            <button id="welcome-open" class="button button-primary">Open project</button><button id="welcome-setup" class="button button-quiet">Set up Studio…</button>
          </div>
        </div>
        <section id="side-preview" aria-label="Live generated preview" hidden>
          <div class="side-toolbar">
            <select id="side-file" aria-label="Generated file"></select>
            <span id="side-state" role="status"></span>
            <button type="button" id="close-side" aria-label="Close live split">×</button>
          </div>
          <div id="side-code" class="code-editor"></div>
        </section>
        </div>
      </main>
      <aside class="right-rail panel">
        <div class="panel-heading"><span>Generation plan</span><span id="plan-state" class="state-pill">No project</span></div>
        <div id="generation-plan" class="plan-content"><div class="empty-state">Generated output paths, contents, and ownership conflicts appear here before writing.</div></div>
      </aside>
    </div>
    <section class="bottom-dock panel" aria-label="Problems and logs">
      <div class="dock-tabs"><button class="dock-tab active" data-panel="problems">Problems <span id="problem-count" class="count-badge">0</span></button><button class="dock-tab" data-panel="references">References</button><button class="dock-tab" data-panel="chat">Local chat</button><button class="dock-tab" data-panel="agent">Agent review</button><button class="dock-tab" data-panel="git">Git <span id="git-count" class="count-badge">0</span></button><button class="dock-tab" data-panel="logs">Console</button><button class="dock-tab" data-panel="tests">Tests</button><button class="dock-tab" data-panel="architecture">Architecture</button></div>
      <div id="architecture-panel" class="dock-content hidden"></div>
      <div id="tests-panel" class="dock-content hidden">
        <div class="graph-tools"><input id="test-filter" type="search" aria-label="Filter tests" placeholder="Filter by name or file">
          <button id="test-refresh">Refresh</button><button id="test-history">History</button><span id="test-status" role="status"></span></div>
        <div id="test-controls" class="graph-tools" hidden>
          <select id="test-tool" aria-label="Test executable"></select>
          <button id="test-run">Run test…</button><button id="test-batch">Run visible…</button><button id="test-stop" hidden>Stop</button>
          <button id="debug-start" hidden>Debug main…</button>
        </div>
        <div id="test-rows"></div>
        <button id="test-origin" class="button button-quiet" hidden></button>
        <pre id="test-result" role="status" tabindex="0" hidden></pre>
        <pre id="test-program" tabindex="0" hidden></pre>
      </div>
      <div id="problems-panel" class="dock-content"><div class="empty-state compact">Diagnostics from the UC project compiler will appear here.</div></div>
      <div id="references-panel" class="dock-content hidden"><div class="empty-state compact">Find references to a symbol with Shift+F12.</div></div>
      <div id="chat-panel" class="dock-content hidden" aria-label="Local chat">
        <div class="chat-actions">
          <button id="chat-settings" class="button button-secondary">Local model…</button>
          <span id="chat-model"></span>
          <button id="chat-clear" class="button button-quiet">Clear chat</button>
        </div>
        <div id="chat-log" role="log" aria-live="polite"></div>
        <details id="chat-project">
          <summary><span>Project context</span><output></output></summary>
          <div class="chat-actions">
            <label><input type="checkbox" value="settings">Targets, framework and split</label>
            <label><input type="checkbox" value="functions">UC paths, imports and calls</label>
            <label><input type="checkbox" value="models">Models and fields</label>
            <label><input type="checkbox" value="routes">API routes and handlers</label>
          </div>
          <label><input type="checkbox" value="buffers">Include unsaved UC changes in analysis</label>
          <small>Analysis uses the active target. Only selected metadata is included. Check the JSON before sending.</small>
        </details>
        <div id="chat-attachments" aria-live="polite"></div>
        <div class="chat-composer">
          <textarea id="chat-input" rows="2" maxlength="32768" aria-label="Your question" placeholder="Ask about UC or paste a snippet…"></textarea>
          <button id="chat-review" class="button button-primary">Review request…</button>
          <button id="chat-stop" class="button button-danger" disabled>Stop</button>
        </div>
        <div class="chat-actions">
          <select id="chat-mode" aria-label="Chat mode"><option value="ask">Ask</option><option value="edit">Edit selection</option><option value="explain">Explain</option><option value="plan">Plan</option><option value="review">Review</option><option value="debug">Debug</option><option value="test">Test</option><option value="refactor">Refactor</option><option value="architecture">Architecture</option></select>
          <button id="chat-attach" class="button button-secondary">Attach UC file…</button>
          <label><input id="chat-selection" type="checkbox">Include selected UC text</label>
          <label><input id="chat-history" type="checkbox">Include previous turns</label>
          <span id="chat-status" role="status"></span>
        </div>
      </div>
      <div id="agent-panel" class="dock-content agent-review hidden" aria-label="Agent proposal review">
        <div class="agent-toolbar">
          <div><strong>Review an external proposal</strong><p>UC Studio checks each edit against the current source and validates every configured target. Nothing is sent to a model.</p></div>
          <div class="agent-toolbar-actions"><button id="agent-open-proposal" class="button button-secondary" type="button" disabled>Open proposal…</button><button id="agent-refresh-audit" class="button button-quiet" type="button" disabled>Refresh audit</button><button id="agent-undo" class="button button-quiet" type="button" disabled>Undo latest apply</button></div>
        </div>
        <div id="agent-status" class="agent-status" role="status">Open a project, then load a saved UC agent proposal JSON file.</div>
        <div id="agent-proposal-path" class="agent-proposal-path hidden"></div>
        <div id="agent-preview-content" class="agent-preview-content"><div class="empty-state compact">The validated proposal diff will appear here.</div></div>
        <div class="agent-audit-heading"><strong>Local audit history</strong><span id="agent-audit-count" class="count-badge">0</span></div>
        <div id="agent-audit-content" class="agent-audit-content"><div class="empty-state compact">No audit history loaded.</div></div>
        <div class="agent-apply-footer"><span id="agent-accept-summary">Accept each changed source path to enable apply.</span><button id="agent-apply" class="button button-primary" type="button" disabled>Apply accepted proposal</button></div>
      </div>
      <div id="git-panel" class="dock-content git-panel hidden" aria-label="Local Git status and actions">
        <div class="git-toolbar"><div id="git-summary" class="git-summary">Refresh to inspect local Git status.</div><div class="git-toolbar-actions"><button id="git-init" class="button button-quiet" type="button" disabled>Initialize Git</button><button id="git-branches" class="button button-quiet" type="button" disabled>Branches</button><button id="git-tags" class="button button-quiet" type="button" disabled>Tags</button><button id="git-stashes" class="button button-quiet" type="button" disabled>Stashes</button><button id="git-commit" class="button button-primary" type="button" disabled>Commit staged…</button><button id="git-history" class="button button-quiet" type="button" disabled>History</button><button id="git-refresh" class="button button-quiet" type="button" disabled>Refresh</button></div></div>
        <div class="git-safety-note">Initialize Git creates a local repository only when this project is not already inside a repository. Branches, tags, stashes, and commits stay local. Hooks and signing are skipped; remotes are never contacted.</div>
        <div id="git-status-entries" class="git-status-entries"><div class="empty-state compact">Open a project, then refresh Git status.</div></div>
      </div>
      <div id="logs-panel" class="dock-content log-console hidden" aria-label="Developer console">
        <div class="log-toolbar" role="toolbar" aria-label="Console controls">
          <select id="log-severity" aria-label="Filter by severity"><option value="all">All severity</option><option value="error">Errors</option><option value="warning">Warnings</option><option value="info">Info</option></select>
          <select id="log-channel" aria-label="Filter by channel"><option value="all">All channels</option><option value="compiler">Compiler</option><option value="build">Build</option><option value="generation">Generation</option><option value="git">Git</option><option value="workspace">Workspace</option><option value="recovery">Recovery</option><option value="studio">Studio</option></select>
          <select id="log-grouping" aria-label="Group console entries"><option value="none">No grouping</option><option value="channel">Group by channel</option><option value="severity">Group by severity</option></select>
          <input id="log-search" type="search" placeholder="Search logs" aria-label="Search logs" />
          <label class="log-autoscroll"><input id="log-auto-scroll" type="checkbox" checked /><span>Auto scroll</span></label>
          <button id="log-copy" class="button button-quiet" type="button">Copy</button>
          <button id="log-export" class="button button-quiet" type="button">Export</button>
          <button id="log-clear" class="button button-quiet" type="button">Clear</button>
        </div>
        <div id="log-entries" class="log-entries" role="log" aria-live="off"><div class="empty-state compact">Studio, compiler, build, and generation messages will appear here.</div></div>
      </div>
    </section>
    <footer class="statusbar"><span id="footer-target">No target selected</span><span id="footer-message">Local-first · Compiler-backed</span><span>UTF-8</span></footer>
  </div>
  <dialog id="local-model" class="modal" aria-labelledby="model-title-local">
    <form>
      <div class="modal-heading"><h2 id="model-title-local">Local model</h2></div>
      <p>Optional. Choose a trusted server on this computer. It may log or forward requests. Studio does not start a server or verify where it runs inference.</p>
      <label>Provider<select id="local-provider">
        <option value="off">Off</option><option value="lmstudio">LM Studio</option><option value="ollama">Ollama</option>
        <option value="llamacpp">llama.cpp</option><option value="compatible">OpenAI-compatible</option>
      </select></label>
      <label>Port on 127.0.0.1<input id="local-port" type="number" min="1024" max="65535" required></label>
      <label>Model ID<input id="local-name" maxlength="256" autocomplete="off" spellcheck="false" required></label>
      <p>Only the provider, port and model ID are stored locally. Changing them clears this conversation. Saving makes no request.</p>
      <p id="local-error" role="alert"></p>
      <div class="modal-actions"><button type="button" class="button button-quiet" id="local-cancel">Cancel</button><button class="button button-primary" id="local-save">Save</button></div>
    </form>
  </dialog>
  <dialog id="direct-dialog" class="modal" aria-labelledby="direct-heading">
    <div class="modal-heading"><h2 id="direct-heading">Run UC directly</h2></div>
    <code id="direct-project"></code>
    <p>Run trusted UC in memory using the active target profile. No generated files or external runtime. Database operations are unavailable.</p>
    <label><input id="direct-draft" type="checkbox">Include all unsaved UC edits</label>
    <strong id="direct-warning" hidden>Unsaved edits are excluded.</strong>
    <pre id="direct-drafts"></pre>
    <div class="direct-controls">
      <label><span>Entry point</span> <select id="direct-entry" disabled></select></label>
      <button id="direct-refresh" class="button button-secondary">Review again</button>
    </div>
    <p id="direct-status" role="status"></p>
    <pre id="direct-output" tabindex="0" aria-label="Program output"></pre>
    <small>Limits per run · 10 seconds · 10 million steps · 64 KiB output</small>
    <div class="modal-actions">
      <button id="direct-origin" class="button button-quiet" hidden>Go to error</button>
      <button id="direct-close" class="button button-secondary">Close</button>
      <button id="direct-stop" class="button button-danger" hidden>Stop</button>
      <button id="direct-debug" class="button button-secondary" disabled>Debug UC</button>
      <button id="direct-start" class="button button-primary" disabled>Run UC</button>
    </div>
  </dialog>
  <dialog id="chat-files" class="modal" aria-labelledby="chat-files-title">
    <div class="modal-heading"><h2 id="chat-files-title">Attach UC file</h2></div>
    <p>Attach a snapshot with its project-relative path. The editor version includes unsaved changes. Check for secrets before sending.</p>
    <select id="chat-source" aria-label="UC source file" autofocus></select>
    <p id="chat-file-error" role="alert"></p>
    <div class="modal-actions">
      <button id="chat-file-cancel" class="button button-quiet">Cancel</button>
      <button id="chat-editor" class="button button-secondary">Attach editor version</button>
      <button id="chat-disk" class="button button-primary">Attach saved file</button>
    </div>
  </dialog>
  <dialog id="chat-confirm" class="modal" aria-labelledby="chat-confirm-title">
    <div class="modal-heading"><h2 id="chat-confirm-title">Review request</h2></div>
    <p>Check for secrets before sending. The server receives this JSON. Replies are plain text with no tool or file access.</p>
    <code id="chat-endpoint"></code>
    <pre id="chat-body" tabindex="0"></pre>
    <div class="modal-actions"><button id="chat-cancel" class="button button-secondary" autofocus>Cancel</button><button id="chat-send" class="button button-primary">Send once</button></div>
  </dialog>
  <dialog id="setup" class="modal" aria-labelledby="setup-title">
    <div class="modal-heading"><div><span class="eyebrow">UC STUDIO</span><h2 id="setup-title">Set up Studio</h2></div>
      <span id="setup-progress" aria-live="polite"></span></div>
    <section>
      <h3 tabindex="-1">Make Studio yours</h3>
      <p>Work offline without an account. UC Studio generates code locally. Model requests require your approval.</p>
      <label>Language<select id="setup-language"><option value="en" lang="en">English</option><option value="de" lang="de">Deutsch</option></select></label>
      <button id="setup-appearance" class="button button-secondary">Theme, font and zoom…</button>
      <button id="setup-model" class="button button-secondary">Local model…</button>
      <p>Language and appearance changes take effect independently of this setup.</p>
    </section>
    <section hidden>
      <h3 tabindex="-1">Check local tools</h3>
      <p>Studio looks on PATH without running programs. These tools are optional for generating code. Check versions later in Toolchains.</p>
      <div id="setup-tools" role="status"></div>
      <button id="setup-scan" class="button button-quiet">Scan PATH again</button>
    </section>
    <section hidden>
      <h3 tabindex="-1">Choose project defaults</h3>
      <label>Default/editor target<select id="setup-target"><option value="python">Python</option><option value="javascript">JavaScript</option><option value="rust">Rust</option></select></label>
      <label id="setup-folder-label">Default project folder</label>
      <div class="folder-choice"><span id="setup-folder" aria-labelledby="setup-folder-label"></span>
        <button id="setup-browse" class="button button-quiet">Browse…</button>
        <button id="setup-clear" class="button button-quiet">Clear</button></div>
      <p>Review a Hello World project before creating it. You can still change its name and location.</p>
    </section>
    <div id="setup-error" role="alert"></div>
    <div class="modal-actions">
      <button id="setup-skip" class="button button-quiet">Skip setup</button>
      <button id="setup-back" class="button button-quiet">Back</button>
      <button id="setup-next" class="button button-primary">Next</button>
      <button id="setup-finish" class="button button-secondary">Finish</button>
      <button id="setup-example" class="button button-primary">Review example…</button>
    </div>
  </dialog>
  <dialog id="create-dialog" class="modal">
    <form method="dialog" id="create-form">
      <div class="modal-heading"><div><span class="eyebrow">NEW WORKSPACE</span><h2>Create a UC project</h2></div><button id="create-dismiss" type="button" class="close-button" aria-label="Close dialog">×</button></div>
      <button id="native-import" type="button" class="button button-secondary">Import Python or TypeScript…</button>
      <label class="field-label" for="new-name">Project name</label>
      <input id="new-name" name="name" value="my-uc-project" autocomplete="off" required />
      <label class="field-label" for="new-framework">Project template</label>
      <select id="new-framework" name="framework"><option value="">Plain UC</option><option value="flask">Flask 3.1 · Python JSON API</option><option value="fastapi">FastAPI · Python JSON API</option>
        <option value="flask-catalog">Flask · SQLite product catalog</option>
        <option value="fastapi-catalog">FastAPI · SQLite product catalog</option>
      </select>
      <p class="modal-note" id="framework-note" aria-live="polite" hidden></p>
      <label class="field-label" for="new-target">Default/editor target</label>
      <select id="new-target" name="target"><option value="python">Python</option><option value="javascript">JavaScript</option><option value="rust">Rust</option></select>
      <span id="additional-targets-label" class="field-label">Also build for</span>
      <div class="target-choice-list" role="group" aria-labelledby="additional-targets-label">
        <label class="target-choice"><input type="checkbox" value="python" data-additional-target /><span>Python</span></label>
        <label class="target-choice"><input type="checkbox" value="javascript" data-additional-target /><span>JavaScript</span></label>
        <label class="target-choice"><input type="checkbox" value="rust" data-additional-target /><span>Rust</span></label>
      </div>
      <label class="field-label" for="new-split-mode">Generated file layout</label>
      <select id="new-split-mode" name="splitMode"><option value="single">Single generated file</option><option value="function">One generated file per function</option></select>
      <label class="target-choice source-root-toggle"><input id="new-source-root-enabled" type="checkbox" /><span>Use a recursive UC source folder</span></label>
      <label class="field-label" for="new-source-root">UC source folder</label>
      <input id="new-source-root" name="sourceRoot" value="src" autocomplete="off" disabled />
      <p class="modal-note">The source folder must be a safe project-relative path. Single-source projects remain the default.</p>
      <label class="field-label" for="new-generation">File generation on this device</label>
      <select id="new-generation">
        <option value="manual">Manual</option>
        ${generationDelays.map(ms => `<option value="${ms}">Auto Generate after ${ms / 1000} s</option>`).join("")}
      </select>
      <p class="modal-note">Auto Generate saves valid edits and updates generated files. Live preview works in either mode.</p>
      <label class="target-choice source-root-toggle"><input id="new-git" type="checkbox" /><span>Initialize a local Git repository</span></label>
      <p class="modal-note">Files stay untracked. No commit or remote is created.</p>
      <div class="folder-choice"><span id="create-location">Choose a parent folder</span><button id="choose-location" type="button" class="button button-quiet">Browse…</button></div>
      <div class="modal-actions"><button id="create-cancel" type="button" class="button button-quiet">Cancel</button><button id="create-submit" class="button button-primary" value="default">Create project</button></div>
    </form>
  </dialog>
  <dialog id="fix-dialog" class="modal" aria-labelledby="fix-title">
    <form method="dialog">
      <div class="modal-heading"><div><span class="eyebrow">UC SOURCE</span><h2 id="fix-title">Quick fix</h2></div><button class="close-button" aria-label="Close dialog">×</button></div>
      <div id="fix-list"></div>
      <p class="modal-note">Select a change to apply it in the editor. Escape cancels.</p>
    </form>
  </dialog>
  <dialog id="rename-dialog" class="modal">
    <form method="dialog" id="rename-form">
      <div class="modal-heading"><div><span class="eyebrow">UC SYMBOL</span><h2>Rename symbol</h2></div><button id="rename-dismiss" type="button" class="close-button" aria-label="Close dialog">×</button></div>
      <label class="field-label" for="rename-name">New name</label>
      <input id="rename-name" name="name" autocomplete="off" required />
      <p class="modal-note">UC checks the rename before applying it to this file's unsaved buffer.</p>
      <div class="modal-actions"><button id="rename-cancel" type="button" class="button button-quiet">Cancel</button><button id="rename-submit" class="button button-primary" value="default">Rename in source</button></div>
    </form>
  </dialog>
  <dialog id="new-source-dialog" class="modal">
    <form method="dialog" id="new-source-form">
      <div class="modal-heading"><div><span class="eyebrow">PROJECT EXPLORER</span><h2>New UC source file</h2></div><button id="new-source-dismiss" type="button" class="close-button" aria-label="Close dialog">×</button></div>
      <label class="field-label" for="new-source-path">Project-relative path</label>
      <input id="new-source-path" name="path" autocomplete="off" spellcheck="false" required />
      <p class="modal-note">The file must be inside the project's source root. Missing folders in the path will be created.</p>
      <div class="modal-actions"><button id="new-source-cancel" type="button" class="button button-quiet">Cancel</button><button id="new-source-submit" class="button button-primary" value="default">Create file</button></div>
    </form>
  </dialog>
  <dialog id="file-rename-dialog" class="modal" aria-labelledby="file-rename-title">
    <form method="dialog" id="file-rename-form">
      <div class="modal-heading"><div><span class="eyebrow">PROJECT EXPLORER</span><h2 id="file-rename-title">Rename UC source</h2></div><button id="file-rename-dismiss" type="button" class="close-button" aria-label="Cancel file rename">×</button></div>
      <label class="field-label" for="file-rename-path">New project-relative path</label>
      <input id="file-rename-path" name="path" autocomplete="off" spellcheck="false" required />
      <p id="file-rename-note" class="modal-note">The destination must stay inside the project, and its folder must already exist.</p>
      <div class="modal-actions"><button id="file-rename-cancel" type="button" class="button button-quiet">Cancel</button><button id="file-rename-submit" class="button button-primary" value="default">Rename file</button></div>
    </form>
  </dialog>
  <dialog id="delete-source-dialog" class="modal" aria-labelledby="delete-source-title">
    <form method="dialog" id="delete-source-form">
      <div class="modal-heading"><div><span class="eyebrow">PROJECT EXPLORER</span><h2 id="delete-source-title">Delete UC source?</h2></div><button id="delete-source-dismiss" type="button" class="close-button" aria-label="Cancel source deletion">×</button></div>
      <p class="modal-note">This permanently removes the selected file. Review the exact project path and full disk path before confirming. UC Studio blocks deletion while another included source imports this file.</p>
      <p id="delete-source-relative" class="close-tab-path"></p>
      <p id="delete-source-absolute" class="close-tab-path"></p>
      <div class="modal-actions"><button id="delete-source-cancel" type="button" class="button button-quiet">Keep file</button><button id="delete-source-submit" class="button button-danger" value="default">Delete this source</button></div>
    </form>
  </dialog>
  <dialog id="quick-open-dialog" class="modal quick-open-modal" aria-labelledby="quick-open-title">
    <form method="dialog" id="quick-open-form">
      <div class="modal-heading"><div><span class="eyebrow">PROJECT FILES</span><h2 id="quick-open-title">Quick open</h2></div><button class="close-button" value="cancel" aria-label="Close dialog">×</button></div>
      <label class="field-label" for="quick-open-query">Search source and generated files</label>
      <input id="quick-open-query" name="query" type="search" autocomplete="off" spellcheck="false" />
      <div id="quick-open-results" class="quick-open-results" role="listbox" aria-label="Project files"></div>
      <p class="modal-note">Use ↑ and ↓ to choose a file and Enter to open it. Ctrl/Cmd+P opens this dialog.</p>
    </form>
  </dialog>
  <dialog id="recent-dialog" class="modal recent-dialog" aria-labelledby="recent-title">
    <form method="dialog">
      <div class="modal-heading"><div><span class="eyebrow">WORKSPACE</span><h2 id="recent-title">Recent projects</h2></div><button class="close-button" value="cancel" aria-label="Close dialog">×</button></div>
      <input type="search" aria-label="Filter recent projects" placeholder="Search by project, path or target" spellcheck="false" autocomplete="off">
      <div class="recent-list"></div>
      <p class="modal-note recent-note" role="status"></p>
      <div class="modal-actions"><button type="button" class="button button-quiet recent-clear">Clear unpinned</button><button type="button" class="button button-primary recent-browse">Browse folders…</button></div>
    </form>
  </dialog>
  <dialog id="project-search-dialog" class="modal project-search-modal" aria-labelledby="project-search-title">
    <form method="dialog" id="project-search-form">
      <div class="modal-heading"><div><span class="eyebrow">PROJECT SOURCES</span><h2 id="project-search-title">Find in files</h2></div><button class="close-button" value="cancel" aria-label="Close dialog">×</button></div>
      <label class="field-label" for="project-search-query">Search included UC source files</label>
      <input id="project-search-query" aria-describedby="project-search-help" name="query" type="search" autocomplete="off" spellcheck="false" />
      <div class="project-search-options" role="group" aria-label="Search options">
        <label><input id="project-search-case" type="checkbox">Match case</label>
        <label><input id="project-search-word" type="checkbox">Whole word</label>
        <label><input id="project-search-regex" type="checkbox">Regex</label>
      </div>
      <p class="modal-note" id="project-search-help" hidden>Rust regex, one line at a time. Empty matches are skipped. Lookaround and backreferences are unavailable.</p>
      <div id="project-search-results" class="quick-open-results project-search-results" role="listbox" aria-label="Text matches"></div>
      <p id="project-search-summary" class="modal-note" role="status" aria-live="polite">Enter text, then press Enter to search. Open unsaved buffers are included.</p>
      <div class="modal-actions"><button id="project-search-submit" type="button" class="button button-primary">Search</button></div>
    </form>
  </dialog>
  <dialog id="command-palette-dialog" class="modal quick-open-modal" aria-labelledby="command-palette-title">
    <form method="dialog" id="command-palette-form">
      <div class="modal-heading"><div><span class="eyebrow">UC STUDIO</span><h2 id="command-palette-title">Command palette</h2></div><button class="close-button" value="cancel" aria-label="Close dialog">×</button></div>
      <label class="field-label" for="command-palette-query">Search available commands</label>
      <input id="command-palette-query" name="query" type="search" autocomplete="off" spellcheck="false" />
      <div id="command-palette-results" class="quick-open-results" role="listbox" aria-label="Available commands"></div>
      <p class="modal-note">Use ↑ and ↓ to choose a command and Enter to run it. Ctrl/Cmd+Shift+P opens this palette.</p>
    </form>
  </dialog>
  <dialog id="tool-dialog" class="modal" aria-labelledby="tool-title">
    <div class="modal-heading"><div><span class="eyebrow">LOCAL SETUP</span><h2 id="tool-title">Toolchains</h2></div>
      <button id="tool-close" class="close-button" aria-label="Close toolchains">×</button></div>
    <p>Only use trusted executables. Validation checks a temporary copy of generated code including unsaved edits. It does not run your project.</p>
    <div id="tool-list"></div>
    <button id="tool-rescan" class="button button-quiet">Scan PATH again</button>
  </dialog>
  <dialog id="merge-dialog" class="modal git-diff-modal" aria-labelledby="merge-path">
    <div class="git-diff-dialog-content">
      <div class="modal-heading"><div><span class="eyebrow">FILE CHANGED ON DISK</span><h2 id="merge-path"></h2></div></div>
      <p id="merge-status" aria-live="polite"></p>
      <div id="merge-choices">
        <section><h3>Previously loaded</h3><pre id="merge-base"></pre></section>
        <section><h3>Editor</h3><pre id="merge-mine"></pre><button id="merge-use-mine" class="button">Use editor change</button></section>
        <section><h3>On disk</h3><pre id="merge-disk"></pre><button id="merge-use-disk" class="button">Use disk change</button></section>
      </div>
      <textarea id="merge-result" aria-label="Combined UC source" spellcheck="false"></textarea>
      <div class="compare-actions"><button id="merge-cancel" class="button">Cancel save</button><button id="merge-apply" class="button button-primary">Apply to editor</button></div>
    </div>
  </dialog>
  <dialog id="client-dialog" class="modal" aria-labelledby="client-title">
    <form id="client-form">
      <div class="modal-heading"><div><span class="eyebrow">PROJECT EXPORT</span><h2 id="client-title">TypeScript API client</h2></div>
        <button id="client-close" type="button" class="close-button" aria-label="Close client preview">×</button></div>
      <label class="field-label" for="client-path">Filename in project root</label>
      <div class="client-destination">
        <input id="client-path" maxlength="120" spellcheck="false" autocomplete="off" required>
        <button id="client-check" type="submit" class="button button-secondary">Preview</button>
      </div>
      <p id="client-status" role="status"></p>
      <pre id="client-code" tabindex="0" aria-label="TypeScript generated from saved UC files"></pre>
      <div class="modal-actions">
        <button id="client-compare" type="button" class="button button-secondary" hidden>Compare files</button>
        <button id="client-create" type="button" class="button button-primary" disabled>Create file</button>
      </div>
    </form>
  </dialog>
  <dialog id="reverse-dialog" class="modal" aria-labelledby="reverse-title">
    <form method="dialog">
      <div class="modal-heading"><div><span class="eyebrow">REVERSE IMPORT</span><h2 id="reverse-title">Review UC changes</h2></div>
        <button class="close-button" aria-label="Close review">×</button></div>
      <p id="reverse-native"></p>
      <p id="reverse-status" role="status"></p>
      <div id="reverse-changes"></div>
      <div class="agent-apply-footer"><span id="reverse-count"></span><button type="button" class="button button-primary" disabled id="reverse-apply">Apply to UC</button></div>
    </form>
  </dialog>
  <dialog id="compare-dialog" class="modal git-diff-modal" aria-labelledby="compare-path">
    <div class="git-diff-dialog-content">
      <div class="modal-heading"><div><span class="eyebrow">COMPARE</span><h2 id="compare-path"></h2></div><button id="compare-close" class="close-button" aria-label="Close comparison">×</button></div>
      <div class="compare-actions">
        <button id="compare-prev" class="button">Previous change</button>
        <span id="compare-position" aria-live="polite"></span>
        <button id="compare-next" class="button">Next change</button>
        <button id="compare-restore" class="button" hidden></button>
      </div>
      <div class="compare-labels"><span id="compare-left"></span><span id="compare-right"></span></div>
      <div id="compare-host"></div>
    </div>
  </dialog>
  <dialog id="git-diff-dialog" class="modal git-diff-modal" aria-labelledby="git-diff-title">
    <div class="git-diff-dialog-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-diff-title">File diff</h2></div><button id="git-diff-close" class="close-button" type="button" aria-label="Close diff">×</button></div>
      <p id="git-diff-path" class="git-diff-path"></p>
      <div class="git-diff-columns">
        <section><h3>Staged</h3><pre id="git-diff-staged"></pre></section>
        <section><h3>Unstaged</h3><pre id="git-diff-unstaged"></pre></section>
      </div>
    </div>
  </dialog>
  <dialog id="git-blame-dialog" class="modal git-blame-modal" aria-labelledby="git-blame-title">
    <div class="git-blame-content-wrap">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-blame-title">Line history</h2></div><button id="git-blame-close" class="close-button" type="button" aria-label="Close line history">×</button></div>
      <p id="git-blame-summary" class="git-diff-path"></p>
      <div id="git-blame-entries" class="git-blame-entries"><div class="empty-state compact">Select Blame on a tracked changed file to inspect line history.</div></div>
    </div>
  </dialog>
  <dialog id="git-history-dialog" class="modal git-history-modal" aria-labelledby="git-history-title">
    <div class="git-diff-dialog-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-history-title">Commit history</h2></div><button id="git-history-close" class="close-button" type="button" aria-label="Close history">×</button></div>
      <div id="git-history-entries" class="git-history-entries"><div class="empty-state compact">Loading local commit history…</div></div>
    </div>
  </dialog>
  <dialog id="test-history-dialog" class="modal source-history-modal" aria-labelledby="test-history-title">
    <div class="source-history-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL HISTORY</span><h2 id="test-history-title">Test runs</h2></div>
        <button id="close-test-history" class="close-button" aria-label="Close test history">×</button></div>
      <p class="modal-note" id="test-history-note" role="status"></p>
      <div class="source-history-columns">
        <div class="source-history-entries" id="past-runs" aria-label="Test runs"></div>
        <div class="source-history-entries" id="past-cases" aria-label="Test results"></div>
      </div>
      <div class="modal-actions"><button class="button button-quiet" id="clear-test-history">Clear project history…</button></div>
    </div>
  </dialog>
  <dialog id="source-history-dialog" class="modal source-history-modal" aria-labelledby="source-history-title">
    <div class="source-history-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL SOURCE HISTORY</span><h2 id="source-history-title">Saved file versions</h2></div><button id="source-history-close" class="close-button" type="button" aria-label="Close file history">×</button></div>
      <p id="source-history-summary" class="modal-note">Loading saved versions…</p>
      <div class="source-history-columns">
        <div id="source-history-entries" class="source-history-entries"><div class="empty-state compact">Loading saved versions…</div></div>
        <pre id="source-history-preview" class="source-history-preview">Choose a saved version to preview it.</pre>
      </div>
      <p id="source-history-note" class="modal-note">Versions are stored locally in UC Studio's application data and are independent of Git.</p>
      <div class="modal-actions"><button id="source-history-cancel" class="button button-quiet" type="button">Close</button><button id="source-history-load" class="button button-primary" type="button" disabled>Load version into editor</button></div>
    </div>
  </dialog>
  <dialog id="git-commit-dialog" class="modal git-commit-modal" aria-labelledby="git-commit-title">
    <form id="git-commit-form">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-commit-title">Commit staged changes</h2></div><button id="git-commit-close" class="close-button" type="button" aria-label="Cancel commit">×</button></div>
      <p id="git-commit-summary" class="modal-note"></p>
      <div id="git-commit-files" class="git-commit-files" aria-label="Reviewed staged paths"></div>
      <label class="field-label" for="git-commit-message">Commit message</label>
      <textarea id="git-commit-message" rows="4" maxlength="10000" required spellcheck="true"></textarea>
      <p class="modal-note">Only the staged index is committed. Unstaged edits remain in the working tree. Git hooks and commit signing are disabled for this action.</p>
      <p id="git-commit-error" class="git-commit-error hidden" role="alert"></p>
      <div class="modal-actions"><button id="git-commit-cancel" class="button button-quiet" type="button">Cancel</button><button id="git-commit-submit" class="button button-primary" type="submit">Create local commit</button></div>
    </form>
  </dialog>
  <dialog id="git-branches-dialog" class="modal git-branches-modal" aria-labelledby="git-branches-title">
    <div class="git-branches-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-branches-title">Local branches</h2></div><button id="git-branches-close" class="close-button" type="button" aria-label="Close branches">×</button></div>
      <p id="git-branches-summary" class="modal-note">Loading local branches…</p>
      <p id="git-branches-action-note" class="modal-note"></p>
      <div id="git-branches-entries" class="git-branches-entries"></div>
      <form id="git-branch-create-form" class="git-branch-create-form">
        <label class="field-label" for="git-branch-name">New branch name</label>
        <div class="git-branch-create-row"><input id="git-branch-name" type="text" maxlength="255" autocomplete="off" spellcheck="false" required /><button id="git-branch-create" class="button button-primary" type="submit">Create and switch</button></div>
      </form>
      <p id="git-branches-error" class="git-commit-error hidden" role="alert"></p>
      <p class="modal-note">Branch switches and fast-forward merges reload open files from disk. Merge commits and conflicts are not supported. UC Studio skips Git hooks and only uses local branches.</p>
    </div>
  </dialog>
  <dialog id="git-branch-delete-dialog" class="modal" aria-labelledby="git-branch-delete-title">
    <form id="git-branch-delete-form">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-branch-delete-title">Delete this branch?</h2></div><button id="git-branch-delete-close" type="button" class="close-button" aria-label="Cancel branch deletion">×</button></div>
      <p id="git-branch-delete-ref" class="close-tab-path"></p>
      <p class="modal-note">This uses Git's safe delete. The active branch cannot be deleted, and Git refuses a branch that has not been merged into the current branch.</p>
      <div class="modal-actions"><button id="git-branch-delete-cancel" type="button" class="button button-quiet">Keep branch</button><button id="git-branch-delete-confirm" type="submit" class="button button-danger">Delete merged branch</button></div>
    </form>
  </dialog>
  <dialog id="git-tags-dialog" class="modal git-tags-modal" aria-labelledby="git-tags-title">
    <div class="git-tags-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-tags-title">Local tags</h2></div><div class="git-tags-heading-actions"><button id="git-tags-refresh" class="button button-quiet" type="button">Refresh</button><button id="git-tags-close" class="close-button" type="button" aria-label="Close tags">×</button></div></div>
      <p id="git-tags-summary" class="modal-note">Loading local tags…</p>
      <p id="git-tags-error" class="git-commit-error hidden" role="alert"></p>
      <div id="git-tags-entries" class="git-tags-entries"></div>
      <form id="git-tag-create-form" class="git-tag-create-form">
        <h3>Create an annotated tag at the reviewed HEAD</h3>
        <label class="field-label" for="git-tag-name">Tag name</label>
        <input id="git-tag-name" type="text" maxlength="255" autocomplete="off" spellcheck="false" required />
        <label class="field-label" for="git-tag-annotation">Annotation</label>
        <textarea id="git-tag-annotation" rows="3" maxlength="16384" required spellcheck="true"></textarea>
        <p class="modal-note">Existing tags show their annotation subject. A new annotated tag points to the current commit; dirty worktree changes are not included.</p>
        <div class="modal-actions"><button id="git-tag-create" class="button button-primary" type="submit">Create local tag</button></div>
      </form>
    </div>
  </dialog>
  <dialog id="git-stashes-dialog" class="modal git-stashes-modal" aria-labelledby="git-stashes-title">
    <div class="git-stashes-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-stashes-title">Stashes</h2></div><div class="git-stashes-heading-actions"><button id="git-stashes-refresh" class="button button-quiet" type="button">Refresh</button><button id="git-stashes-close" class="close-button" type="button" aria-label="Close stashes">×</button></div></div>
      <p id="git-stashes-summary" class="modal-note">Loading local stashes…</p>
      <p id="git-stashes-error" class="git-commit-error hidden" role="alert"></p>
      <section class="git-stash-review"><h3>Current changes</h3><div id="git-stash-changes" class="git-stash-changes"></div></section>
      <div id="git-stashes-entries" class="git-stashes-entries"></div>
      <form id="git-stash-create-form" class="git-stash-create-form">
        <h3>Save current changes</h3>
        <label class="field-label" for="git-stash-message">Stash description</label>
        <input id="git-stash-message" type="text" maxlength="10000" autocomplete="off" required />
        <p class="modal-note">Tracked and untracked paths in the review above will be stashed. Save open UC buffers first, then refresh; creating a stash leaves the worktree clean.</p>
        <div class="modal-actions"><button id="git-stash-create" class="button button-primary" type="submit">Create local stash</button></div>
      </form>
    </div>
  </dialog>
  <dialog id="git-stash-drop-dialog" class="modal" aria-labelledby="git-stash-drop-title">
    <form id="git-stash-drop-form">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL GIT</span><h2 id="git-stash-drop-title">Drop this stash?</h2></div><button id="git-stash-drop-close" type="button" class="close-button" aria-label="Cancel dropping stash">×</button></div>
      <p id="git-stash-drop-ref" class="close-tab-path"></p>
      <p id="git-stash-drop-subject" class="modal-note"></p>
      <p class="modal-note">Dropping removes this local stash entry. The action cannot be undone in UC Studio.</p>
      <div class="modal-actions"><button id="git-stash-drop-cancel" type="button" class="button button-quiet">Keep stash</button><button id="git-stash-drop-confirm" type="submit" class="button button-danger">Drop stash permanently</button></div>
    </form>
  </dialog>
  <dialog id="close-tab-dialog" class="modal" aria-labelledby="close-tab-title">
    <div class="close-tab-content">
      <div class="modal-heading"><div><span class="eyebrow">UNSAVED SOURCE</span><h2 id="close-tab-title">Close this file?</h2></div><button id="close-tab-dismiss" class="close-button" type="button" aria-label="Cancel closing the file">×</button></div>
      <p id="close-tab-path" class="close-tab-path"></p>
      <p id="close-tab-note" class="modal-note"></p>
      <div class="modal-actions"><button id="close-tab-cancel" class="button button-quiet" type="button">Cancel</button><button id="close-tab-discard" class="button button-quiet" type="button">Discard changes</button><button id="close-tab-save" class="button button-primary" type="button">Save &amp; close</button></div>
    </div>
  </dialog>
  <dialog id="unsaved-workspace-dialog" class="modal" aria-labelledby="unsaved-workspace-title">
    <div class="close-tab-content">
      <div class="modal-heading"><div><span class="eyebrow">UNSAVED SOURCES</span><h2 id="unsaved-workspace-title">Unsaved changes</h2></div><button id="unsaved-workspace-dismiss" class="close-button" type="button" aria-label="Stay in this workspace">×</button></div>
      <p id="unsaved-workspace-message" class="modal-note"></p>
      <ul id="unsaved-workspace-files" class="unsaved-workspace-files"></ul>
      <div class="modal-actions"><button id="unsaved-workspace-cancel" class="button button-quiet" type="button">Stay here</button><button id="unsaved-workspace-discard" class="button button-quiet" type="button">Discard and continue</button><button id="unsaved-workspace-save" class="button button-primary" type="button">Save and continue</button></div>
    </div>
  </dialog>
  <dialog id="quit-recovery-dialog" class="modal" aria-labelledby="quit-recovery-title" aria-describedby="quit-recovery-note">
    <form method="dialog" class="close-tab-content">
      <h2 id="quit-recovery-title">Could not update recovery data</h2>
      <p id="quit-recovery-note" class="modal-note"></p>
      <div class="modal-actions">
        <button class="button button-primary" value="stay" autofocus>Stay in UC Studio</button>
        <button class="button button-quiet" value="quit">Quit anyway</button>
      </div>
    </form>
  </dialog>
  <dialog id="recovery-dialog" class="modal recovery-dialog" aria-labelledby="recovery-title">
    <div class="close-tab-content">
      <div class="modal-heading"><div><span class="eyebrow">LOCAL CRASH RECOVERY</span><h2 id="recovery-title">Recover unsaved edits?</h2></div></div>
      <p id="recovery-summary" class="modal-note"></p>
      <ul id="recovery-files" class="unsaved-workspace-files"></ul>
      <section id="draft-preview" hidden>
        <div><strong id="draft-name"></strong><button id="draft-copy" type="button" class="button">Copy text</button><button id="draft-save" type="button" class="button">Save copy</button></div>
        <textarea id="draft-text" readonly spellcheck="false" aria-labelledby="draft-name"></textarea>
        <span id="draft-feedback" role="status"></span>
      </section>
      <p class="modal-note">Restored text stays in the editor as unsaved changes. UC Studio will not overwrite project files until you save them.</p>
      <div class="modal-actions"><button id="recovery-discard" class="button button-quiet" type="button">Discard recovery data</button><button id="recovery-restore" class="button button-primary" type="button">Restore into editor</button></div>
    </div>
  </dialog>
  <div id="toast" class="toast" role="status" aria-live="polite"></div>
`;

const $ = (selector) => document.querySelector(selector);
setupLanguage(root, () => {
  if (project) {
    showEditorTarget();
    const offset = $("#generation-plan").scrollTop;
    renderPlan();
    $("#generation-plan").scrollTop = offset;
  }
}, message => showToast(message, "warning"));
const tree = $("#project-tree");
const fileTabs = $("#file-tabs");
const editorHost = $("#editor-host");
const sidePreview = createSidePreview($("#side-preview"), $("#side-file"), $("#side-state"), $("#side-code"), jumpFromPreview);
async function openCheckedFunction(file) {
  const key = "source:" + file.path;
  if (actionBusy || (activeKey !== key && !(await openSource(file.path)))) return;
  if (activeKey !== key || recoveryContentHash(documents.get(key).text) !== file.hash) {
    showToast("Source changed. Refresh before jumping.", "warning");
    return;
  }
  await navigateToDiagnostic({source:file.path, line:file.line, column:file.column});
}

async function editDiagram(graph) {
  const root = project?.root;
  const auto = autoGenerateEnabled;
  const current = () => root && project?.root === root && !actionBusy &&
    !diskConflict() && autoGenerateEnabled === auto;
  if (!current()) return showToast("Finish pending work and resolve disk changes first.", "warning");
  try {
    const constructors = graph.models.length ? await invoke("model_constructors", {
      hashes:graph.hashes, overrides:otherSources(documents,null,true),
    }) : [];
    if (!current() || document.querySelector("dialog[open]")) return;
    graph = {...graph, constructors};
  } catch (error) { return showToast(String(error), "warning"); }
  modelDialog(graph, documents.get(activeKey)?.path, auto, async (path, owner, code, sites, value) => {
    const key = "source:" + path;
    if (!current() || (activeKey !== key && !(await openSource(path)))) {
      throw Error("Cannot open this source. Refresh the diagram.");
    }
    const view = editorView;
    const entry = documents.get(key);
    if (!current() || !view || view.state.readOnly || activeKey !== key ||
        !entry || recoveryContentHash(entry.text) !== graph.hashes[path]) {
      throw Error("Source changed. Refresh the diagram before editing.");
    }
    const doc = view.state.doc;
    const edit = modelInsertion(doc, owner, code);
    const overrides = otherSources(documents, null, true);
    const byFile = new Map();
    if (value !== null) {
      if ((value.length+2)*sites.length > 10*1024*1024) throw Error("Constructor updates exceed 10 MiB.");
      for (const site of sites) {
        if (!byFile.has(site.path)) byFile.set(site.path,[]);
        byFile.get(site.path).push(site);
      }
    }
    const changes = view.state.changes([edit, ...constructorEdits(doc.toString(), byFile.get(path) ?? [], value)]
      .sort((a,b) => a.from-b.from));
    const contents = changes.apply(doc).toString();
    const related = [];
    for (const [file,hits] of byFile) {
      if (file === path) continue;
      const existing = documents.get("source:"+file);
      const before = existing?.text ?? await invoke("read_source", {relativePath:file});
      if (recoveryContentHash(before) !== graph.hashes[file]) throw Error("Source changed. Refresh the diagram.");
      const parts = [];
      let start = 0;
      for (const {from,insert} of constructorEdits(before,hits,value)) {
        parts.push(before.slice(start,from),insert);
        start = from;
      }
      parts.push(before.slice(start));
      related.push({entry:existing ?? new SourceDocument(file,before), existing, before, after:parts.join("")});
    }
    const {diagnostics} = await invoke("validate_source", {
      relativePath:path, contents, overrides, modelHashes:graph.hashes,
      modelChanges:Object.fromEntries(related.map(({entry,after}) => [entry.path,after])),
    });
    const error = diagnostics.find(item => item.severity === "error");
    if (error) throw Error([error.target, error.code, error.message || "Invalid model edit"].filter(Boolean).join(" · "));
    const latest = otherSources(documents, null, true);
    if (!current() || view !== editorView || activeKey !== key || doc !== view.state.doc ||
        related.some(({entry,existing,before}) => documents.get(entry.key) !== existing || entry.text !== before) ||
        view.state.readOnly || Object.keys(latest).length !== Object.keys(overrides).length ||
        Object.keys(overrides).some(p => overrides[p] !== latest[p])) {
      throw Error("Project changed during validation. Refresh the diagram.");
    }
    const pos = changes.mapPos(edit.from,-1) + edit.insert.indexOf(code);
    for (const {entry} of related) documents.set(entry.key,entry);
    view.dispatch({changes, selection:EditorSelection.cursor(pos),
      effects:related.length ? relatedEdits.of(related.map(({entry,before,after}) => ({entry,before,after}))) : [],
      annotations:isolateHistory.of("full"), scrollIntoView:true});
    showToast(owner ? "Field inserted in "+owner.name : "Model inserted in "+path, "success");
  });
}

const refreshArchitecture = architecture($("#architecture-panel"), () => ({
  project, outputs:liveOutputs ?? project?.outputs ?? [], target:editorTarget, live:Boolean(liveOutputs),
  pending:previewState || (!liveOutputs && !project?.plan_valid ? "Resolve compiler diagnostics to view the graph." : ""),
}), async file => {
  if (actionBusy) return;
  if (!file.input) return openOutput(file);
  if (!file.name) return openSource(file.path);
  await openCheckedFunction(file);
}, message => showToast(message, "warning"), (target, workflow, sqlite) =>
  invoke("source_graph", {target, workflow, sqlite, overrides:otherSources(documents, null, true)}), editDiagram);
let testRevision = 0, testTimer, testCases = [];
let testRun = null, lastBatch = null;
const openTestHistory = historyDialog($("#test-history-dialog"), () => project?.root);
$("#test-history").onclick = openTestHistory;
const visibleCases = () => visibleTests(testCases, $("#test-filter").value);
function stopTest() {
  const run = testRun;
  if (!run) return Promise.resolve();
  if (!run.cancelled) {
    run.cancelled = true;
    $("#test-stop").disabled = true;
    if (run.ticket) void invoke("cancel_test", {target:run.target, ticket:run.ticket}).catch(() => {});
  }
  return run.done;
}

function showTestResult(label, details = "", outcome = "", origin = null) {
  const jump = $("#test-origin");
  jump.hidden = !origin;
  jump.onclick = null;
  if (origin) {
    const location = {...origin, root:project.root, target:editorTarget};
    jump.textContent = "Go to assertion · " + origin.path + ":" + (origin.line + 1);
    jump.onclick = () => openNativeOrigin(location, "Source changed. Run the test again.");
  }
  const output = $("#test-result");
  output.textContent = [label, details].filter(Boolean).join("\n");
  output.dataset.outcome = outcome;
  output.hidden = false;
  output.scrollTop = 0;
  output.scrollIntoView({block:"nearest"});
}

async function prepareTestRun(revision, workspace, target, selected, preview, snapshot) {
  const inventory = await invoke("find_toolchains");
  if (revision !== testRevision) return;
  const paths = inventory.find(row => row.target === target)?.paths ?? [];
  const tool = $("#test-tool"), start = $("#test-run"), stop = $("#test-stop");
  const batch = $("#test-batch");
  tool.replaceChildren(...paths.map(path => new Option(path, path)));
  if (!paths.length) {
    showTestResult("No executable found. Check Toolchains, then refresh Tests.");
    return;
  }
  $("#test-controls").hidden = false;
  const debug = $("#debug-start");
  debug.hidden = target !== "python";
  debug.textContent = selected ? "Debug test…" : "Debug main…";
  debug.onclick = () => {
    if (target !== "python" || actionBusy || testRun || windowClose.pending || revision !== testRevision || !paths.includes(tool.value)) return;
    const path = tool.value;
    if (!window.confirm("Debug " + (selected || "main") + " (python) with\n" + path +
      "\n\nRuns local code, including unsaved edits, with your account permissions. No time limit. Only debug trusted code and tools.")) return;
    openDebugger({workspace, path, selected, snapshot, overrides:otherSources(documents, null, true)});
  };
  start.hidden = !selected;
  batch.disabled = !visibleCases().length;
  tool.disabled = start.disabled = false;
  stop.hidden = true;
  stop.onclick = stopTest;
  start.onclick = () => launch(false);
  batch.onclick = () => launch(true);
  async function launch(multiple) {
    if (actionBusy || windowClose.pending || revision !== testRevision || !paths.includes(tool.value)) return;
    const path = tool.value;
    const cases = multiple ? visibleCases() : [];
    if (multiple && !cases.length) return;
    const names = cases.map(test => test.name);
    const label = multiple ? names.length + " visible tests" : selected;
    const description = multiple ? "\n\n" + cases.slice(0, 12).map(test => test.name + " · " + test.path).join("\n") +
      (cases.length > 12 ? "\n… and " + (cases.length - 12) + " more in the filtered list" : "") : "";
    if (!window.confirm("Run " + label + " (" + target + ") with\n" + path + description +
      "\n\nThis runs local code with your account permissions, including unsaved edits. Only run trusted code and tools. Execution limit 10 seconds per test.")) return;
    batch.disabled = start.disabled = tool.disabled = true;
    await stopTest();
    if (revision !== testRevision || actionBusy || windowClose.pending) {
      if (revision === testRevision) batch.disabled = start.disabled = tool.disabled = false;
      return;
    }
    const run = {target, cancelled:false};
    testRun = run;
    const results = multiple ? batchReport(names) : null;
    const history = {names:multiple ? names : [selected], target, draft:Boolean(dirtySource()), started:Date.now(),
      results:results?.results ?? new Map()};
    lastBatch = results;
    renderTests();
    stop.hidden = stop.disabled = false;
    $("#test-status").textContent = "Running " + label + "…";
    showTestResult("Running " + label + "…");
    run.done = (async () => {
      try {
        run.ticket = await invoke("begin_test", {target});
        if (run.cancelled) {
          await invoke("cancel_test", {target, ticket:run.ticket});
          return;
        }
        const request = {workspace, target, path, ticket:run.ticket, overrides:otherSources(documents, null, true)};
        if (multiple) {
          let complete;
          const delivered = new Promise(resolve => { complete = resolve; });
          const progress = new Channel(event => {
            if (event.finished) return complete();
            if (revision !== testRevision || run.cancelled || testRun !== run) return;
            if (event.report || event.error) {
              results.record(event);
              displayBatchResult(event.name);
            } else {
              $("#test-status").textContent = (results.results.size + 1) + "/" + names.length + " · " + event.name;
            }
          });
          await invoke("run_test_batch", {...request, names, snapshot, progress});
          await Promise.race([delivered, new Promise(resolve => setTimeout(resolve, 2000))]);
          if (revision !== testRevision || run.cancelled) return;
          if (results.results.size !== names.length) throw Error("Incomplete test report");
          $("#test-status").textContent = results.summary();
          showTestResult(results.summary(), "Select a result to inspect its output.", results.outcome);
          return;
        }
        const report = await invoke("run_test", {...request, selected, preview});
        if (revision !== testRevision || run.cancelled) return;
        const outcome = report.passed ? "Passed" : report.status === "Timed out" ? report.status : "Failed";
        history.results.set(selected, {label:outcome, ms:report.elapsed_ms});
        const summary = outcome + " · " + selected + " · " + target + " · " + report.elapsed_ms + " ms";
        showTestResult(summary, [report.stdout, report.stderr, report.passed ? "" : report.status].filter(Boolean).join("\n"),
          report.passed ? "passed" : "failed", report.origin);
        $("#test-status").textContent = summary;
      } catch (error) {
        history.error = true;
        if (revision === testRevision && !run.cancelled) {
          $("#test-status").textContent = "Could not run " + label;
          showTestResult("Could not run " + label, String(error), "failed");
        }
      } finally {
        if (testRun === run) testRun = null;
        try {
          saveRun(localStorage, workspace, {...history, cancelled:run.cancelled});
          if (project?.root === workspace && $("#test-history-dialog").open) openTestHistory();
        } catch {
          showToast("Could not save this test run. Check available storage or clear project test history.", "warning");
        }
        if (revision === testRevision) {
          if (run.cancelled) {
            const message = "Cancelled · " + (results ? results.summary() : selected);
            $("#test-status").textContent = message;
            showTestResult(message);
          }
          start.disabled = tool.disabled = false;
          batch.disabled = !visibleCases().length;
          stop.hidden = true;
        }
      }
    })();
  }
}
const visibleTestRows = new Map();
function displayBatchResult(name) {
  const result = lastBatch?.results.get(name);
  const row = visibleTestRows.get(name);
  if (!row || !result) return;
  const inspect = document.createElement("button");
  inspect.textContent = result.label;
  inspect.dataset.result = result.label === "Passed" ? "passed" : "failed";
  inspect.setAttribute("aria-label", result.label + " · " + name + " · View output");
  inspect.onclick = () => showTestResult(result.title, result.detail, inspect.dataset.result, result.origin);
  row.insertBefore(inspect, row.lastElementChild);
}
function renderTests() {
  visibleTestRows.clear();
  const visible = visibleCases();
  $("#test-batch").textContent = "Run visible (" + visible.length + ")…";
  $("#test-batch").disabled = !visible.length || $("#test-tool").disabled;
  const rows = $("#test-rows");
  rows.replaceChildren();
  for (const test of visible) {
    const row = document.createElement("div");
    const jump = document.createElement("button");
    jump.textContent = test.name + "  ·  " + test.path + ":" + test.line;
    jump.onclick = () => openCheckedFunction(test);
    const preview = document.createElement("button");
    setLabel(preview, "Preview");
    preview.setAttribute("aria-label", "Preview " + test.name);
    preview.onclick = () => refreshTests(test.name);
    row.append(jump, preview);
    visibleTestRows.set(test.name, row);
    displayBatchResult(test.name);
    rows.append(row);
  }
  if (!rows.childElementCount && testCases.length) setLabel(rows, "No matching tests.");
}

function refreshTests(selected = null, delay = 0) {
  const revision = ++testRevision;
  clearTimeout(testTimer);
  const hidden = $("#tests-panel").classList.contains("hidden");
  if (hidden && !testCases.length) return;
  void stopTest();
  lastBatch = null;
  visibleTestRows.clear();
  $("#test-batch").onclick = null;
  $("#test-controls").hidden = true;
  $("#test-run").onclick = null;
  $("#test-result").hidden = true;
  $("#test-origin").hidden = true;
  $("#test-origin").onclick = null;
  $("#test-result").textContent = "";
  testCases = [];
  const code = $("#test-program");
  code.hidden = true;
  code.textContent = "";
  $("#test-rows").replaceChildren();
  if (hidden) return;
  const status = $("#test-status");
  if (!project) { setLabel(status, "Open a project to discover tests."); return; }
  const target = editorTarget, workspace = project.root;
  status.textContent = "Checking " + target + "…";
  testTimer = setTimeout(async () => {
    try {
      const result = await invoke("discover_tests", {workspace, target, selected, overrides:otherSources(documents, null, true)});
      if (revision !== testRevision) return;
      testCases = result.tests;
      renderTests();
      status.textContent = target + " · " + (selected ? selected + " · preview only" :
        testCases.length ? testCases.length + " discovered · not run" : "No tests. Add @test before fn.");
      if (selected) {
        code.textContent = result.preview;
        code.hidden = false;
        code.scrollTop = code.scrollHeight;
      }
      if (testCases.length || target === "python") await prepareTestRun(revision, workspace, target, selected, result.preview, result.snapshot);
    } catch (error) {
      if (revision === testRevision) status.textContent = String(error);
    }
  }, delay);
}
$("#test-filter").oninput = renderTests;
$("#test-refresh").onclick = () => refreshTests();
let testInputs = null;
function refreshGraph() {
  refreshArchitecture();
  // Cursor moves and opening the failure site can both refresh generated
  // previews. Keep the report while the checked editor inputs are unchanged.
  if ($("#tests-panel").classList.contains("hidden")) {
    if (testInputs) refreshTests();
    testInputs = null;
    return;
  }
  const drafts = new Map([...documents.values()].filter(entry => entry.kind === "source" && entry.dirty)
    .map(entry => [entry.path, entry.editorSession]));
  if (testInputs?.project === project && testInputs.target === editorTarget &&
      drafts.size === testInputs.drafts.size && [...drafts].every(([path, token]) => testInputs.drafts.get(path) === token)) return;
  testInputs = {project, target:editorTarget, drafts};
  refreshTests(null, 300);
}
let splitEnabled = false;
try { splitEnabled = localStorage.getItem("uc-studio:live-split") === "on"; } catch {}

function currentSourceLocation() {
  const entry = documents.get(activeKey);
  if (!editorView || entry?.kind !== "source" || project?.split !== "function") return undefined;
  return sourceLocation(editorView.state, entry.path);
}

function renderPreviewWarning() {
  const host = $("#preview-warning");
  const active = documents.get(activeKey);
  const visible = active?.kind === "output" || (active?.kind === "source" && splitEnabled);
  const error = previewError ?? (!previewState && !liveOutputs && !project?.plan_valid
    ? project?.diagnostics?.find(item => item.severity === "error") : null);
  if (!visible || !error) {
    host.hidden = true;
    return;
  }
  const path = relativeSourcePath(error);
  const hasOutput = active.kind === "output" ? Boolean(active.text) : sidePreview.hasCode();
  const warning = previewWarning(error, hasOutput, path);
  host.querySelector("strong").textContent = warning.title;
  host.querySelector("span").textContent = warning.detail;
  host.title = warning.detail;
  const jump = host.querySelector("button");
  const canJump = path && project.files.includes(path);
  setLabel(jump, canJump ? "Go to error" : "Show problems");
  jump.onclick = () => {
    if (actionBusy || host.hidden) return;
    if (canJump) void navigateToDiagnostic(error);
    else document.querySelector(".dock-tab[data-panel='problems']").click();
  };
  host.hidden = false;
}

function renderSidePreview() {
  const enabled = splitEnabled && documents.get(activeKey)?.kind === "source";
  $("#split-live").setAttribute("aria-pressed", String(enabled));
  if (!enabled) sidePreview.hide();
  else sidePreview.show(displayedOutputs(), editorTarget, previewState || (liveOutputs ? "Live · unsaved" : ""), currentSourceLocation());
  renderPreviewWarning();
}

function toggleSidePreview() {
  splitEnabled = !splitEnabled;
  try { localStorage.setItem("uc-studio:live-split", splitEnabled ? "on" : "off"); } catch {}
  renderSidePreview();
  if (splitEnabled) validationTimer.flush();
  editorView?.focus();
}
$("#split-live").onclick = $("#close-side").onclick = toggleSidePreview;
const toast = $("#toast");
const setDiagnosticsEffect = StateEffect.define();
const diagnosticsField = StateField.define({
  create: () => Decoration.none,
  update(decorations, transaction) {
    if (transaction.docChanged) return Decoration.none;
    for (const effect of transaction.effects) {
      if (effect.is(setDiagnosticsEffect)) return diagnosticDecorations(transaction.state, effect.value);
    }
    return decorations;
  },
  provide: (field) => EditorView.decorations.from(field),
});

function diagnosticDecorations(state, diagnostics) {
  const decorations = [];
  for (const diagnostic of diagnostics) {
    const lineNumber = Number(diagnostic.line || 0);
    if (!Number.isInteger(lineNumber) || lineNumber < 1 || lineNumber > state.doc.lines) continue;
    const startLine = state.doc.line(lineNumber);
    const endLineNumber = Number(diagnostic.endLine || lineNumber);
    const endLine = state.doc.line(Math.min(Math.max(endLineNumber, lineNumber), state.doc.lines));
    const from = offsetForColumn(startLine, diagnostic.column || 1);
    let to = endLine.number === startLine.number
      ? offsetForColumn(endLine, diagnostic.endColumn || Number(diagnostic.column || 1) + 1)
      : startLine.to;
    to = Math.max(from, Math.min(endLine.number === startLine.number ? startLine.to : endLine.to, to));
    const kind = diagnostic.severity === "warning" ? "warning" : "error";
    decorations.push(Decoration.line({ class: `cm-uc-diagnostic-line-${kind}` }).range(startLine.from));
    if (to > from) {
      decorations.push(Decoration.mark({
        class: `cm-uc-diagnostic-${kind}`,
        attributes: { title: `${diagnostic.code || "UC"}: ${diagnostic.message || "Compiler diagnostic"}` },
      }).range(from, to));
    }
  }
  return Decoration.set(decorations, true);
}

function requestEditorFeature(action, view, position) {
  const docEntry = documents.get(activeKey);
  if (!project || docEntry?.kind !== "source") return null;
  const target = editorTarget || project.target;
  const sourceText = docEntry.text;
  const line = view.state.doc.lineAt(position);
  const overrides = otherSources(documents, docEntry);
  return invoke("inspect_source", {
    relativePath: docEntry.path,
    contents: sourceText,
    line: line.number - 1,
    character: position - line.from,
    action,
    target,
    overrides,
  }).then((result) => ({ result, docEntry, sourceText, target }));
}

let previewJump = 0;
async function jumpFromPreview(view, { identifier, path, line }) {
  if (!project || actionBusy) return;
  const request = ++previewJump;
  const snapshot = project;
  const key = activeKey;
  const doc = view.state.doc;
  const sequence = validationSequence;
  const target = editorTarget;
  const current = () => request === previewJump && !actionBusy && snapshot === project &&
    key === activeKey && target === editorTarget && sequence === validationSequence &&
    view.dom.isConnected && doc === view.state.doc;
  try {
    const overrides = otherSources(documents, null, true);
    const location = identifier
      ? await invoke("generated_definition", { target, identifier, overrides })
      : await invoke("generated_statement", { target, path, line, hash: recoveryContentHash(doc.toString()), overrides });
    if (!current()) return;
    if (!location || !project.sources.includes(location.path)) {
      showToast(identifier ? "No matching UC definition in the current sources. Check Problems."
        : "This generated line has no corresponding UC statement.", "info");
      return;
    }
    const sourceKey = "source:" + location.path;
    let source = documents.get(sourceKey);
    if (!source) {
      const text = await invoke("read_source", {relativePath: location.path});
      if (!current()) return;
      source = documents.get(sourceKey) ?? new SourceDocument(location.path, text);
    }
    if (!identifier && recoveryContentHash(source.text) !== location.hash) {
      showToast("Source changed. Refresh the preview and try again.", "warning");
      return;
    }
    if (sourceKey !== key) {
      documents.set(sourceKey, closedTabs.restore(source));
      activateDocument(sourceKey);
    }
    const pos = lspOffset(editorView.state, location);
    const expected = identifier?.startsWith("_uc_fn_") ? "fn" : location.name;
    if (pos === null || (identifier && editorView.state.sliceDoc(pos, pos + expected.length) !== expected)) {
      showToast("The source changed. Refresh the preview and try again.", "warning");
      return;
    }
    editorView.dispatch({ selection: EditorSelection.cursor(pos), effects: EditorView.scrollIntoView(pos, {y: "center"}) });
    editorView.focus();
  } catch (error) {
    if (current()) showToast(String(error), "error");
  }
}

function jumpToDefinition(view, position = view.state.selection.main.head) {
  const request = requestEditorFeature("definition", view, position);
  if (!request) return false;
  request.then(async ({ result, docEntry, sourceText, target: requestTarget }) => {
    if (activeKey !== docEntry.key || docEntry.text !== sourceText || editorTarget !== requestTarget || !editorView) return;
    const start = result?.range?.start;
    if (!start || !Number.isInteger(start.line) || !Number.isInteger(start.character)) {
      showToast("No UC definition at this position.", "info");
      return;
    }
    const targetPath = result.sourcePath || docEntry.path;
    if (targetPath !== docEntry.path && !(await openSource(targetPath))) return;
    if (docEntry.text !== sourceText || !editorView) return;
    const lineNumber = Math.min(start.line + 1, editorView.state.doc.lines);
    const line = editorView.state.doc.line(lineNumber);
    const target = Math.min(line.to, line.from + start.character);
    editorView.dispatch({ selection: EditorSelection.cursor(target), scrollIntoView: true });
    editorView.focus();
  }).catch((error) => showToast(String(error), "error"));
  return true;
}

function formatDocument(view) {
  if (!view || view.state.readOnly || actionBusy || documents.get(activeKey)?.kind !== "source") return false;
  const original = view.state.doc;
  invoke("format_source", { contents: original.toString() }).then(edits => {
    if (editorView !== view || actionBusy || !applyFormatting(view, original, edits)) {
      return showToast("Editor changed. Format again when ready.", "info");
    }
    if (!edits.length) showToast("Document already formatted.", "info");
    if (!document.querySelector("dialog[open]")) view.focus();
  }).catch(error => showToast(String(error), "warning"));
  return true;
}

let fixSequence = 0;
function quickFix(view) {
  if (!view || view.state.readOnly || actionBusy) return false;
  const request = ++fixSequence;
  const state = view.state;
  const head = state.selection.main.head;
  const pending = requestEditorFeature("codeAction", view, head);
  if (!pending) return false;
  const current = () => request === fixSequence && view === editorView && !actionBusy &&
    state.doc === view.state.doc && head === view.state.selection.main.head;
  pending.then(({result, target}) => {
    if (!current() || target !== editorTarget || document.querySelector("dialog[open]")) return;
    const fixes = result.map(action => prepareFix(state, action)).filter(Boolean);
    if (!fixes.length) return showToast("No punctuation fix available on this line.", "info");
    const dialog = $("#fix-dialog");
    const list = $("#fix-list");
    list.replaceChildren();
    for (const fix of fixes) {
      const option = document.createElement("button");
      option.type = "button";
      const code = document.createElement("code");
      const added = document.createElement("mark");
      added.textContent = fix.insert;
      code.append(fix.before, added, fix.after);
      option.append(fix.title, code);
      option.onclick = () => {
        dialog.close();
        if (!current() || target !== editorTarget || !fix.apply(view)) {
          showToast("The source changed. Request a fresh quick fix.", "warning");
          return;
        }
        view.focus();
      };
      list.append(option);
    }
    dialog.onclose = () => list.replaceChildren();
    dialog.showModal();
    list.firstElementChild.focus();
  }).catch(error => { if (current()) showToast(String(error), "error"); });
  return true;
}

function clearReferenceResults() {
  currentReferenceResults = null;
  renderReferences();
}

function renderReferences() {
  const host = $("#references-panel");
  if (!host) return;
  host.replaceChildren();
  const data = currentReferenceResults;
  if (!data || data.docEntry.text !== data.sourceText || !data.references.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    setLabel(empty, "Find references to a symbol with Shift+F12.");
    host.append(empty);
    return;
  }
  for (const reference of data.references) {
    const start = reference?.range?.start;
    if (!start || !Number.isInteger(start.line)) continue;
    const sourcePath = reference.sourcePath || data.docEntry.path;
    const sourceEntry = documents.get(`source:${sourcePath}`);
    const snippetText = reference.snippet || sourceEntry?.text.split(/\r?\n/)[start.line]?.trim() || `Line ${start.line + 1}`;
    const row = document.createElement("div");
    row.className = "reference-row";
    row.setAttribute("role", "button");
    row.setAttribute("tabindex", "0");
    const location = document.createElement("span");
    location.className = "reference-location";
    location.textContent = `${sourcePath}:${start.line + 1}`;
    const snippet = document.createElement("span");
    snippet.className = "reference-snippet";
    snippet.textContent = snippetText;
    row.append(location, snippet);
    const navigate = async () => {
      if (data.docEntry.text !== data.sourceText) return;
      if (sourcePath !== documents.get(activeKey)?.path && !(await openSource(sourcePath))) return;
      if (!editorView) return;
      const offset = lspOffset(editorView.state, start);
      if (offset === null) return;
      editorView.dispatch({ selection: EditorSelection.cursor(offset), scrollIntoView: true });
      editorView.focus();
    };
    row.addEventListener("click", navigate);
    row.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      navigate();
    });
    host.append(row);
  }
  if (!host.childElementCount) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    setLabel(empty, "No references in this source file.");
    host.append(empty);
  }
}

function showReferences(view, position = view.state.selection.main.head) {
  const request = requestEditorFeature("references", view, position);
  if (!request) return false;
  request.then(({ result, docEntry, sourceText, target }) => {
    if (activeKey !== docEntry.key || docEntry.text !== sourceText || editorTarget !== target || !editorView) return;
    const references = Array.isArray(result) ? result.filter((reference) => reference?.range?.start) : [];
    currentReferenceResults = { docEntry, sourceText, references };
    renderReferences();
    $(".dock-tab[data-panel='references']").click();
    showToast(references.length ? `Found ${references.length} project references.` : "No project references found.", "info");
  }).catch((error) => showToast(String(error), "error"));
  return true;
}

function beginRename(view, position = view.state.selection.main.head) {
  const request = requestEditorFeature("prepareRename", view, position);
  if (!request) return false;
  request.then(({ result, docEntry, sourceText, target }) => {
    if (activeKey !== docEntry.key || docEntry.text !== sourceText || editorTarget !== target || !editorView) return;
    if (typeof result?.placeholder !== "string" || !result.placeholder) {
      showToast("Place the cursor on a UC function or local variable to rename it.", "info");
      return;
    }
    const line = view.state.doc.lineAt(position);
    pendingRename = { docEntry, sourceText, target, placeholder: result.placeholder, line: line.number - 1, character: position - line.from };
    $("#rename-name").value = result.placeholder;
    $("#rename-dialog").showModal();
    $("#rename-name").focus();
    $("#rename-name").select();
  }).catch((error) => showToast(String(error), "error"));
  return true;
}

async function submitRename(event) {
  event.preventDefault();
  if (event.submitter?.value === "cancel") {
    $("#rename-dialog").close();
    return;
  }
  const pending = pendingRename;
  const newName = $("#rename-name").value;
  if (!pending) return;
  if (newName === "") {
    showToast("Enter a UC identifier.", "warning");
    return;
  }
  if (newName === pending.placeholder) {
    $("#rename-dialog").close();
    showToast("The symbol already has that name.", "info");
    return;
  }
  if (activeKey !== pending.docEntry.key || pending.docEntry.text !== pending.sourceText || editorTarget !== pending.target || !editorView) {
    $("#rename-dialog").close();
    showToast("The source changed. Start the rename again.", "warning");
    return;
  }
  const submitButton = $("#rename-submit");
  submitButton.disabled = true;
  try {
    const root = project.root;
    const view = editorView;
    const original = view.state.doc;
    const overrides = otherSources(documents, pending.docEntry);
    const result = await invoke("inspect_source", {
      relativePath: pending.docEntry.path,
      contents: pending.sourceText,
      line: pending.line,
      character: pending.character,
      action: "rename",
      target: pending.target,
      newName,
      overrides,
    });
    if (activeKey !== pending.docEntry.key || pending.docEntry.text !== pending.sourceText || editorTarget !== pending.target || !editorView) {
      throw new Error("The source changed. Start the rename again.");
    }
    const files = Array.isArray(result?.files) ? result.files : [];
    if (!files.length) {
      $("#rename-dialog").close();
      showToast("Rename was rejected; check the identifier and compiler diagnostics.", "warning");
      return;
    }
    const prepared = new Map();
    const renamedOverrides = { ...overrides };
    for (const file of files) {
      if (!project.sources.includes(file?.path) || !Array.isArray(file.edits) || prepared.has(file.path)) {
        throw new Error("UC returned an invalid rename result.");
      }
      const existing = documents.get("source:" + file.path);
      const entry = existing ?? new SourceDocument(file.path, await invoke("read_source", {relativePath:file.path}));
      const before = entry.text;
      if (existing && entry !== pending.docEntry && overrides[file.path] !== before) {
        throw Error(`${file.path} changed. Start the rename again.`);
      }
      const text = entry === pending.docEntry ? original.toString() : before;
      const {changes, after} = renamePlan(text, file.edits, pending.placeholder, newName);
      prepared.set(file.path, {entry, existing, before, changes, after});
      renamedOverrides[file.path] = after;
    }
    const active = prepared.get(pending.docEntry.path);
    if (!active || active.entry !== pending.docEntry) throw Error("Missing active source in rename.");
    const renamedSource = active.after;
    delete renamedOverrides[pending.docEntry.path];
    const { diagnostics } = await invoke("validate_source", {
      relativePath: pending.docEntry.path,
      contents: renamedSource,
      overrides: renamedOverrides,
    });
    const errors = diagnostics.filter((diagnostic) => diagnostic.severity === "error");
    if (errors.length) {
      const affectedTargets = [...new Set(errors.map((diagnostic) => diagnostic.target).filter(Boolean))];
      throw new Error(`Rename would introduce ${errors.length} compiler error${errors.length === 1 ? "" : "s"}${affectedTargets.length ? ` for ${affectedTargets.join(", ")}` : ""}.`);
    }
    const related = [...prepared.values()].filter(item => item !== active);
    const latest = otherSources(documents, pending.docEntry);
    if (pendingRename !== pending || !$("#rename-dialog").open || project?.root !== root ||
        editorView !== view || view.state.doc !== original || view.state.readOnly ||
        editorTarget !== pending.target || activeKey !== pending.docEntry.key ||
        Object.keys(overrides).length !== Object.keys(latest).length ||
        Object.keys(overrides).some(path => overrides[path] !== latest[path]) ||
        [...prepared.values()].some(({entry,existing,before}) =>
          documents.get(entry.key) !== existing || entry.diskStatus || entry.text !== before)) {
      throw new Error("The source changed. Start the rename again.");
    }
    $("#rename-dialog").close();
    for (const {entry} of related) documents.set(entry.key,entry);
    view.dispatch({
      changes:active.changes,
      effects:related.length ? relatedEdits.of(related.map(({entry,before,after}) => ({entry,before,after}))) : [],
      annotations:isolateHistory.of("full"),
    });
    renderFileTabs();
    showToast(`Renamed to ${newName}. Save the changed source files to keep it.`, "success");
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    pendingRename = null;
    submitButton.disabled = false;
  }
}

const ucHoverTooltip = hoverTooltip(async (view, position) => {
  const request = requestEditorFeature("hover", view, position);
  if (!request) return null;
  try {
    const { result, docEntry, sourceText, target } = await request;
    if (activeKey !== docEntry.key || docEntry.text !== sourceText || editorTarget !== target) return null;
    const contents = result?.contents;
    const text = typeof contents === "string" ? contents : contents?.value;
    if (typeof text !== "string" || !text) return null;
    return {
      pos: position,
      end: position,
      above: true,
      create() {
        const dom = document.createElement("div");
        dom.className = "uc-hover-tooltip";
        dom.textContent = text;
        return { dom };
      },
    };
  } catch {
    return null;
  }
}, { hoverTime: 500 });

function showToast(message, kind = "info") {
  toast.textContent = uiText(message);
  toast.dataset.kind = kind;
  toast.classList.add("visible");
  window.clearTimeout(showToast.timeout);
  showToast.timeout = window.setTimeout(() => toast.classList.remove("visible"), 3500);
}

function setBusy(value, message = "") {
  actionBusy = value;
  if (editorView) {
    const active = documents.get(activeKey);
    editorView.dispatch({ effects: editorEditability.reconfigure(editorAccess(!value && active?.kind === "source")) });
  }
  setLabel($("#toolbar-status"), message || (project ? "Workspace ready" : "Open a project to begin"));
  updateActions();
  if (!value) windowClose.whenIdle();
}

function loadAutoGeneratePreferences(workspaceRoot, initialGeneration) {
  if (!initialGeneration && autoGenerateProjectRoot === workspaceRoot) return;
  validationTimer.cancel();
  window.clearTimeout(autoGenerationTimer);
  autoGenerationTimer = null;
  validationSequence += 1;
  autoGenerationSequence += 1;
  autoGenerationPending = false;
  autoGenerationDeadline = 0;
  autoGenerateProjectRoot = workspaceRoot;
  autoGenerateEnabled = false;
  autoGenerateDebounceMs = 1000;
  try {
    const saved = initialGeneration ?? JSON.parse(localStorage.getItem(`uc-studio:auto-generate:${workspaceRoot}`) || "null");
    if (typeof saved?.enabled === "boolean") autoGenerateEnabled = saved.enabled;
    if (generationDelays.includes(saved?.debounceMs)) autoGenerateDebounceMs = saved.debounceMs;
  } catch {
    // Keep safe defaults when browser storage is unavailable or malformed.
  }
  $("#auto-generate").checked = autoGenerateEnabled;
  $("#auto-generate-debounce").value = String(autoGenerateDebounceMs);
}

function persistAutoGeneratePreferences() {
  if (!project) return;
  try {
    localStorage.setItem(`uc-studio:auto-generate:${project.root}`, JSON.stringify({
      enabled: autoGenerateEnabled,
      debounceMs: autoGenerateDebounceMs,
    }));
  } catch (error) {
    appendLog(`Could not save Auto Generate preferences: ${String(error)}`);
  }
}

function setAutoGenerateStatus(message) {
  if (!actionBusy && project) setLabel($("#toolbar-status"), message);
}

function recoveryNeedsReview() {
  for (const entry of documents.values()) {
    if (entry.dirty && entry.recovered) return true;
  }
  return false;
}

function diskConflict() {
  for (const entry of documents.values()) if (entry.diskStatus) return true;
  return false;
}

function beginAutoGenerationDebounce() {
  if (!project || !autoGenerateEnabled) return;
  if (diskConflict()) {
    cancelPendingAutoGeneration();
    setAutoGenerateStatus("Auto Generate paused · review source changes on disk");
    return;
  }
  if (recoveryNeedsReview()) {
    cancelPendingAutoGeneration();
    setAutoGenerateStatus("Auto Generate paused · save or discard restored edits first");
    return;
  }
  window.clearTimeout(autoGenerationTimer);
  autoGenerationTimer = null;
  autoGenerationPending = true;
  autoGenerationDeadline = Date.now() + autoGenerateDebounceMs;
  autoGenerationSequence += 1;
}

function cancelPendingAutoGeneration() {
  window.clearTimeout(autoGenerationTimer);
  autoGenerationTimer = null;
  autoGenerationPending = false;
  autoGenerationDeadline = 0;
  autoGenerationSequence += 1;
}

function persistWorkspaceSession(workspaceRoot, { discardChanges = false } = {}) {
  if (project?.root !== workspaceRoot || restoringOpenFiles) return Promise.resolve();
  const openDocuments = [...documents.values()].filter(entry => entry.kind !== "source" || entry.diskStatus !== "unavailable");
  let openFiles = openDocuments.map((entry) => ({ kind: entry.kind, path: entry.path }));
  const active = documents.get(activeKey);
  const activeFile = active ? { kind: active.kind, path: active.path } : null;
  if (openFiles.length > 128) {
    openFiles = openFiles.slice(-128);
    if (activeFile && !openFiles.some((file) => file.kind === activeFile.kind && file.path === activeFile.path)) openFiles[0] = activeFile;
  }
  const openSourcePaths = new Set(openFiles.filter((file) => file.kind === "source").map((file) => file.path));
  const dirtySources = discardChanges ? [] : openDocuments
    .filter((entry) => entry.kind === "source" && entry.dirty && openSourcePaths.has(entry.path))
    .map((entry) => entry.path);
  const save = workspaceSessionSaveChain.catch(() => {}).then(async () => {
    if (project?.root !== workspaceRoot) return;
    await invoke("save_open_files", {
      workspaceRoot,
      openFiles,
      dirtySources,
      activeFile: activeFile && openFiles.some((file) => file.kind === activeFile.kind && file.path === activeFile.path) ? activeFile : null,
    });
    recent.saveTabs(workspaceRoot, openFiles, activeFile);
  });
  workspaceSessionSaveChain = save;
  return save;
}

function scheduleWorkspaceSessionSave() {
  if (!project || restoringOpenFiles) return;
  window.clearTimeout(workspaceSessionTimer);
  const workspaceRoot = project.root;
  workspaceSessionTimer = window.setTimeout(async () => {
    workspaceSessionTimer = null;
    try {
      await persistWorkspaceSession(workspaceRoot);
    } catch (error) {
      if (project?.root === workspaceRoot) appendLog(`Could not save open-file session: ${String(error)}`);
    }
  }, 250);
}

async function flushWorkspaceSessionSave(options) {
  window.clearTimeout(workspaceSessionTimer);
  workspaceSessionTimer = null;
  await workspaceSessionSaveChain.catch(() => {});
  if (!project || restoringOpenFiles) return;
  try {
    await persistWorkspaceSession(project.root, options);
  } catch (error) {
    if (project) appendLog(`Could not save open-file session: ${String(error)}`);
  }
}

const recoveryBaselines = new WeakMap();

function recoveryBaselineHash(entry) {
  const text = entry.savedText ?? "";
  const cached = recoveryBaselines.get(entry);
  if (cached?.text === text) return cached.hash;
  const hash = recoveryContentHash(text);
  recoveryBaselines.set(entry, { text, hash });
  return hash;
}

const formerSources = new WeakSet();
function currentRecoveryBuffers() {
  const files = [];
  for (const entry of documents.values()) {
    if (entry.kind !== "source") continue;
    const included = project?.sources.includes(entry.path);
    if (!included && !formerSources.has(entry)) continue;
    const unavailable = !included || entry.diskStatus === "unavailable";
    if (!entry.dirty && !unavailable) continue;
    files.push({path:entry.path, contents:entry.text, baselineHash:recoveryBaselineHash(entry), unavailable});
  }
  return files;
}

async function persistRecoverySnapshot(workspaceRoot = project?.root, files = currentRecoveryBuffers(), discardAll = false) {
  if (!workspaceRoot) return Promise.resolve();
  if (files.length > MAX_RECOVERY_BUFFER_FILES) {
    throw new Error("recovery snapshot exceeds the 128-file limit");
  }
  let contentsBytes = 0;
  const encoder = new TextEncoder();
  for (const file of files) {
    const bytes = encoder.encode(file.contents).length;
    if (bytes > MAX_SOURCE_BUFFER_BYTES) throw new Error("a recovery buffer exceeds the 10 MiB source limit: " + file.path);
    contentsBytes += bytes;
    if (contentsBytes > MAX_RECOVERY_BUFFER_BYTES) throw new Error("recovery snapshot exceeds the 32 MiB storage limit");
  }
  if (encoder.encode(JSON.stringify(files)).length > MAX_RECOVERY_BUFFER_BYTES) {
    throw new Error("recovery snapshot exceeds the 32 MiB storage limit after serialization");
  }
  const retainPaths = !discardAll && heldDrafts?.workspaceRoot === workspaceRoot ? heldDrafts.paths : [];
  recoveryWriteChain = recoveryWriteChain.catch(() => {}).then(() => invoke("save_recovery_snapshot", {
    workspaceRoot,
    files,
    retainPaths,
  }));
  await recoveryWriteChain;
}

function scheduleRecoverySnapshot() {
  if (!project || recoveryPendingSnapshot) return;
  window.clearTimeout(recoveryTimer);
  const workspaceRoot = project.root;
  recoveryTimer = window.setTimeout(() => {
    recoveryTimer = null;
    if (project?.root !== workspaceRoot) return;
    void persistRecoverySnapshot(workspaceRoot).then(() => {
      recoveryWriteWarningShown = false;
    }).catch(() => {
      appendLog("Could not save the local recovery snapshot.", { channel: "recovery", severity: "warning" });
      if (!recoveryWriteWarningShown) {
        recoveryWriteWarningShown = true;
        showToast("Could not save the local recovery snapshot. Check the Console for details.", "warning");
      }
    });
  }, 750);
}

async function clearRecoverySnapshotForCurrentWorkspace() {
  if (!project) return;
  window.clearTimeout(recoveryTimer);
  recoveryTimer = null;
  await persistRecoverySnapshot(project.root, []);
}

async function flushRecoverySnapshotForCurrentBuffers() {
  if (!project) return;
  window.clearTimeout(recoveryTimer);
  recoveryTimer = null;
  await persistRecoverySnapshot(project.root);
}

async function offerRecoveryForWorkspace(workspaceRoot) {
  if (!project || project.root !== workspaceRoot) return;
  try {
    const snapshot = await invoke("get_recovery_snapshot");
    const files = Array.isArray(snapshot?.files) ? snapshot.files : [];
    if (project?.root !== workspaceRoot) return;
    const unavailable = snapshot.unavailable ?? [];
    const unavailablePaths = unavailable.map(file => file.path);
    heldDrafts = { workspaceRoot, paths: unavailablePaths };
    if (!files.length && !unavailablePaths.length) return;
    appendLog(`Found local recovery data for ${files.length} source buffer${files.length === 1 ? "" : "s"} and ${unavailablePaths.length} unavailable reference${unavailablePaths.length === 1 ? "" : "s"}.`, { channel: "recovery" });
    recoveryPendingSnapshot = { workspaceRoot, files, unavailablePaths, savedAtUnixMs: snapshot.savedAtUnixMs };
    const savedAt = Number.isFinite(Number(snapshot.savedAtUnixMs))
      ? new Date(Number(snapshot.savedAtUnixMs)).toLocaleString()
      : "an earlier session";
    const unavailableSummary = unavailablePaths.length
      ? " " + unavailablePaths.length + " unavailable. You can view and copy these drafts. Studio keeps them for the next launch unless you discard recovery data."
      : "";
    $("#recovery-summary").textContent = "UC Studio found " + files.length + " recoverable source file" + (files.length === 1 ? "" : "s") + " saved " + savedAt + "." + unavailableSummary;
    const list = $("#recovery-files");
    list.replaceChildren();
    for (const file of files) {
      const item = document.createElement("li");
      item.textContent = file.diskMatches
        ? file.path
        : file.path + " — project file changed since this snapshot; recovered text will remain unsaved";
      if (!file.diskMatches) item.className = "recovery-file-changed";
      list.append(item);
    }
    for (const file of unavailable) {
      const item = document.createElement("li");
      const label = document.createElement("span");
      label.textContent = file.path + " · Unavailable";
      const view = document.createElement("button");
      view.type = "button";
      view.className = "button";
      setLabel(view, "View draft");
      view.setAttribute("aria-label", "View draft for " + file.path);
      view.onclick = () => {
        $("#draft-name").textContent = file.path;
        $("#draft-text").value = file.contents;
        $("#draft-feedback").textContent = "";
        $("#draft-preview").hidden = false;
        $("#draft-save").onclick = async () => {
          if (actionBusy) return;
          setBusy(true, "Saving a recovered copy…");
          $("#draft-save").disabled = true;
          try {
            const saved = await invoke("save_source_copy", {contents:file.contents});
            $("#draft-feedback").textContent = saved ? "Copy saved. Recovery data kept." : "Save cancelled.";
          } catch (error) {
            $("#draft-feedback").textContent = String(error);
          } finally {
            $("#draft-save").disabled = false;
            setBusy(false);
          }
        };
        $("#draft-copy").onclick = async () => {
          try {
            await navigator.clipboard.writeText(file.contents);
            setLabel($("#draft-feedback"), "Copied");
          } catch {
            $("#draft-text").select();
            setLabel($("#draft-feedback"), "Text selected. Press Ctrl/Cmd+C to copy.");
          }
        };
        $("#draft-text").focus();
      };
      item.append(label, view);
      item.className = "recovery-file-unavailable";
      list.append(item);
    }
    $("#recovery-restore").textContent = files.length ? "Restore into editor" : "Keep for later";
    updateActions();
    $("#recovery-dialog").showModal();
    $("#recovery-restore").focus();
  } catch {
    appendLog("Could not inspect local recovery data.", { channel: "recovery", severity: "warning" });
    showToast("Could not inspect the local recovery snapshot. Check the Console for details.", "warning");
  }
}

async function restoreRecoverySnapshot() {
  const snapshot = recoveryPendingSnapshot;
  if (!snapshot || snapshot.workspaceRoot !== project?.root || actionBusy) return;
  if (!snapshot.files.length) {
    recoveryPendingSnapshot = null;
    $("#recovery-dialog").close();
    return;
  }
  setBusy(true, "Restoring " + snapshot.files.length + " source buffer" + (snapshot.files.length === 1 ? "" : "s") + "…");
  try {
    const prepared = [];
    for (const file of snapshot.files) {
      const key = "source:" + file.path;
      let docEntry = documents.get(key);
      if (!docEntry) {
        const savedText = await invoke("read_source", { relativePath: file.path });
        docEntry = new SourceDocument(file.path, savedText);
      }
      prepared.push({ docEntry, recoveredText: file.contents });
    }
    cancelPendingAutoGeneration();
    for (const { docEntry, recoveredText } of prepared) {
      documents.set(docEntry.key, docEntry);
      docEntry.text = recoveredText;
      docEntry.dirty = true;
      docEntry.recovered = true;
    }
    const active = prepared.find(({ docEntry }) => docEntry.key === activeKey);
    if (active && editorView) {
      editorView.dispatch({ changes: { from: 0, to: editorView.state.doc.length, insert: active.recoveredText }, userEvent: "input.recovery" });
      setLabel($("#dirty-indicator"), "Unsaved");
      $("#dirty-indicator").className = "unsaved-label";
    } else if (prepared.length) {
      activateDocument(prepared[0].docEntry.key);
    }
    recoveryPendingSnapshot = null;
    $("#recovery-dialog").close();
    renderFileTabs();
    renderTree();
    updateActions();
    scheduleWorkspaceSessionSave();
    scheduleLiveValidation(prepared[0].docEntry, 0);
    scheduleRecoverySnapshot();
    const changedOnDisk = snapshot.files.filter((file) => !file.diskMatches).length;
    appendLog(`Restored ${prepared.length} recovery buffer${prepared.length === 1 ? "" : "s"}; ${changedOnDisk} source file${changedOnDisk === 1 ? "" : "s"} changed on disk.`, { channel: "recovery", severity: changedOnDisk ? "warning" : "info" });
    const message = changedOnDisk
      ? "Restored " + prepared.length + " buffer" + (prepared.length === 1 ? "" : "s") + ". " + changedOnDisk + " project file" + (changedOnDisk === 1 ? " has" : "s have") + " changed since the snapshot; all recovered text remains unsaved."
      : "Restored " + prepared.length + " buffer" + (prepared.length === 1 ? "" : "s") + " as unsaved editor changes.";
    showToast(message, changedOnDisk ? "warning" : "success");
  } catch (error) {
    appendLog("Could not restore local recovery data.", { channel: "recovery", severity: "error" });
    showToast("Could not restore the recovery snapshot: " + String(error), "error");
  } finally {
    setBusy(false, autoGenerateEnabled && recoveryNeedsReview()
      ? "Auto Generate paused · save or discard restored edits first" : "");
  }
}

async function discardRecoverySnapshot() {
  const snapshot = recoveryPendingSnapshot;
  if (!snapshot || actionBusy) return;
  setBusy(true, "Discarding local recovery data…");
  try {
    await persistRecoverySnapshot(snapshot.workspaceRoot, [], true);
    heldDrafts = null;
    appendLog(`Discarded ${snapshot.files.length} recovery buffer${snapshot.files.length === 1 ? "" : "s"} and ${snapshot.unavailablePaths.length} unavailable reference${snapshot.unavailablePaths.length === 1 ? "" : "s"}.`, { channel: "recovery" });
    recoveryPendingSnapshot = null;
    $("#recovery-dialog").close();
    showToast("Local recovery data discarded.", "info");
  } catch (error) {
    appendLog("Could not discard local recovery data.", { channel: "recovery", severity: "error" });
    showToast("Could not discard recovery data: " + String(error), "error");
  } finally {
    setBusy(false);
  }
}

function updateActions() {
  const active = documents.get(activeKey);
  const diskButton = $("#review-disk");
  diskButton.hidden = !active?.diskStatus;
  $("#save-copy").hidden = active?.diskStatus !== "unavailable";
  $("#save-copy").disabled = actionBusy;
  diskButton.disabled = actionBusy;
  setLabel(diskButton, active?.diskStatus === "unavailable" ? "File unavailable · Retry" : "Review disk change");
  const canRenameProjectSource = Boolean(project?.source_root) || project?.sources?.length === 1;
  if ($("#recovery-restore")) $("#recovery-restore").disabled = actionBusy || !recoveryPendingSnapshot;
  if ($("#recovery-discard")) $("#recovery-discard").disabled = actionBusy || !recoveryPendingSnapshot;
  $("#workspace-target").disabled = actionBusy || !project || (project.targets || [project.target]).length < 2;
  $("#save-file").disabled = actionBusy || !active || active.kind !== "source" || !active.dirty;
  $("#source-history").disabled = actionBusy || !active || active.kind !== "source";
  $("#rename-file").disabled = actionBusy || !canRenameProjectSource || active?.kind !== "source" || !project.sources.includes(active.path);
  $("#delete-file").disabled = actionBusy || !project?.source_root || active?.kind !== "source" || !project.sources.includes(active.path);
  $("#rename-symbol").disabled = actionBusy || !project || active?.kind !== "source";
  $("#find-references").disabled = actionBusy || !project || active?.kind !== "source";
  $("#run-uc").disabled = actionBusy || !project;
  $("#preview-project").disabled = actionBusy || !project;
  $("#build-project").disabled = actionBusy || !project || (!project.plan_valid && !dirtySource()) || hasOutputConflicts(project);
  for (const button of document.querySelectorAll("[data-reverse]")) {
    button.disabled = button.dataset.reverse === "baseline" ? $("#build-project").disabled
      : Boolean(actionBusy || dirtySource() || recoveryPendingSnapshot || autoGenerationInFlight);
  }
  $("#auto-generate").disabled = actionBusy || !project;
  $("#auto-generate-debounce").disabled = actionBusy || !project || !autoGenerateEnabled;
  $("#quick-open").disabled = actionBusy || !project;
  $("#find-in-files").disabled = actionBusy || !project;
  $("#find-in-editor").disabled = !active;
  $("#split-live").disabled = active?.kind !== "source";
  $("#new-source").disabled = actionBusy || !project || !project.source_root;
  $("#git-init").disabled = actionBusy || !project || gitStatusLoading || Boolean(gitStatusSnapshot);
  $("#git-init").title = gitStatusSnapshot
    ? "This project already has a Git repository."
    : "Create a local Git repository in this project folder if no repository already exists.";
  $("#git-refresh").disabled = actionBusy || !project || gitStatusLoading;
  $("#git-branches").disabled = actionBusy || !project || gitBranchesLoading;
  $("#git-tags").disabled = actionBusy || !project || gitTagsLoading;
  $("#git-stashes").disabled = actionBusy || !project || gitStashesLoading;
  $("#git-tags-refresh").disabled = actionBusy || !project || gitTagsLoading;
  $("#git-tag-name").disabled = actionBusy || !gitTagsSnapshot?.status?.head || gitTagsLoading;
  $("#git-tag-annotation").disabled = actionBusy || !gitTagsSnapshot?.status?.head || gitTagsLoading;
  $("#git-tag-create").disabled = actionBusy || !gitTagsSnapshot?.status?.head || gitTagsLoading;
  $("#git-tags-close").disabled = actionBusy;
  $("#git-stashes-refresh").disabled = actionBusy || !project || gitStashesLoading;
  $("#git-stash-message").disabled = actionBusy || Boolean(gitStashCreateBlockReason());
  $("#git-stash-create").disabled = actionBusy || Boolean(gitStashCreateBlockReason());
  $("#git-stashes-close").disabled = actionBusy;
  $("#git-stash-drop-close").disabled = actionBusy;
  $("#git-stash-drop-cancel").disabled = actionBusy;
  $("#git-stash-drop-confirm").disabled = actionBusy || !pendingGitStashDrop;
  $("#git-branch-delete-close").disabled = actionBusy;
  $("#git-branch-delete-cancel").disabled = actionBusy;
  $("#git-branch-delete-confirm").disabled = actionBusy || !pendingGitBranchDelete;
  $("#git-commit").disabled = actionBusy || Boolean(gitCommitBlockReason());
  $("#git-commit-submit").disabled = actionBusy;
  $("#git-commit-cancel").disabled = actionBusy;
  $("#git-commit-close").disabled = actionBusy;
  $("#git-commit-message").readOnly = actionBusy;
  $("#git-history").disabled = actionBusy || !project;
  document.querySelectorAll(".git-change-actions button").forEach((button) => { button.disabled = actionBusy; });
  document.querySelectorAll(".file-tab").forEach((tab) => { tab.disabled = actionBusy; });
  $("#open-project").disabled = actionBusy;
  $("#recent-projects").disabled = actionBusy;
  $("#new-project").disabled = actionBusy;
  updateAgentReviewActions();
}

function inferLogChannel(message) {
  const lower = message.toLowerCase();
  if (lower.includes("git status") || lower.startsWith("git ")) return "git";
  if (lower.includes("validation") || lower.includes("compiler") || lower.includes("diagnostic")) return "compiler";
  if (lower.includes("auto generate") || lower.includes("generation")) return "generation";
  if (lower.includes("build") || lower.includes("generated output")) return "build";
  if (lower.includes("workspace") || lower.includes("session")) return "workspace";
  return "studio";
}

function inferLogSeverity(message) {
  const lower = message.toLowerCase();
  if (/\b(error|failed|failure|denied|refused|exception)\b/.test(lower)) return "error";
  if (/\b(warning|conflict|paused|could not|cannot)\b/.test(lower)) return "warning";
  return "info";
}

function redactLogSecrets(message) {
  return message
    .replace(/\b(api[_-]?key|access[_-]?token|password|secret)\s*([:=])\s*(?:"[^"]*"|'[^']*'|[^\s,;]+)/gi, "$1$2[REDACTED]")
    .replace(/\bBearer\s+[A-Za-z0-9._~+/-]+=*/gi, "Bearer [REDACTED]");
}

function visibleLogEntries() {
  const severity = $("#log-severity").value;
  const channel = $("#log-channel").value;
  const query = $("#log-search").value.trim().toLocaleLowerCase();
  return logEntries.filter((entry) => (severity === "all" || entry.severity === severity)
    && (channel === "all" || entry.channel === channel)
    && (!query || `${entry.message}\n${entry.channel}\n${entry.severity}`.toLocaleLowerCase().includes(query)));
}

function sourceLocationsInLog(message) {
  if (!project?.files?.length || !message.toLowerCase().includes(".uc:")) return [];
  const locations = [];
  for (const relativePath of project.files) {
    const variants = new Set([relativePath, absoluteSourcePath(relativePath), relativePath.replaceAll("/", "\\")]);
    for (const candidate of variants) {
      let offset = 0;
      while (offset < message.length) {
        const start = message.indexOf(candidate, offset);
        if (start < 0) break;
        const suffix = message.slice(start + candidate.length);
        const position = suffix.match(/^:(\d+)(?::(\d+))?/);
        if (position) {
          locations.push({
            start,
            end: start + candidate.length + position[0].length,
            path: relativePath,
            line: Number(position[1]),
            column: Number(position[2] || 1),
          });
        }
        offset = start + candidate.length;
      }
    }
  }
  locations.sort((left, right) => left.start - right.start || right.end - left.end);
  return locations.filter((location, index) => !locations.slice(0, index).some((previous) => location.start < previous.end));
}

function createLogEntryRow(entry) {
  const row = document.createElement("div");
  row.className = `log-entry ${entry.severity}`;
  const time = document.createElement("time");
  time.className = "log-time";
  time.dateTime = new Date(entry.timestamp).toISOString();
  time.textContent = new Date(entry.timestamp).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const channel = document.createElement("span");
  channel.className = "log-channel";
  channel.textContent = entry.channel;
  const severity = document.createElement("span");
  severity.className = `log-severity ${entry.severity}`;
  severity.textContent = entry.severity;
  const message = document.createElement("span");
  message.className = "log-message";
  const locations = sourceLocationsInLog(entry.message);
  let cursor = 0;
  for (const location of locations) {
    if (location.start < cursor) continue;
    if (location.start > cursor) message.append(document.createTextNode(entry.message.slice(cursor, location.start)));
    const link = document.createElement("button");
    link.className = "log-source-link";
    link.type = "button";
    link.textContent = entry.message.slice(location.start, location.end);
    link.title = `Open ${location.path} at ${location.line}:${location.column}`;
    link.addEventListener("click", () => void navigateToDiagnostic({
      source: location.path,
      line: location.line,
      column: location.column,
    }));
    message.append(link);
    cursor = location.end;
  }
  if (cursor < entry.message.length) message.append(document.createTextNode(entry.message.slice(cursor)));
  row.append(time, channel, severity, message);
  return row;
}

function renderLogs() {
  const host = $("#log-entries");
  if (!host) return;
  host.replaceChildren();
  const entries = visibleLogEntries();
  if (!entries.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    setLabel(empty, logEntries.length ? "No console entries match these filters." : "Studio, compiler, build, and generation messages will appear here.");
    host.append(empty);
    return;
  }
  const grouping = $("#log-grouping").value;
  if (grouping === "none") {
    for (const entry of entries) host.append(createLogEntryRow(entry));
  } else {
    const groups = new Map();
    for (const entry of entries) {
      const key = grouping === "channel" ? entry.channel : entry.severity;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(entry);
    }
    for (const [label, groupEntries] of groups) {
      const group = document.createElement("details");
      group.className = "log-group";
      group.open = true;
      const heading = document.createElement("summary");
      heading.textContent = `${label} · ${groupEntries.length}`;
      group.append(heading);
      for (const entry of groupEntries) group.append(createLogEntryRow(entry));
      host.append(group);
    }
  }
  if (logAutoScroll && !$("#logs-panel").classList.contains("hidden")) host.scrollTop = host.scrollHeight;
}

function addLogEntry(entry) {
  logEntries.push({
    id: ++logSequence,
    ...entry,
  });
  if (logEntries.length > 2000) logEntries.splice(0, logEntries.length - 2000);
  if (!$("#logs-panel").classList.contains("hidden")) renderLogs();
}

function restoreLogHistory(entries) {
  for (const entry of entries || []) {
    const message = redactLogSecrets(String(entry?.message ?? "").trim());
    if (!message) continue;
    const timestamp = Number(entry?.timestamp);
    logEntries.push({
      id: ++logSequence,
      timestamp: Number.isSafeInteger(timestamp) && timestamp > 0 ? timestamp : Date.now(),
      channel: ["studio", "workspace", "compiler", "build", "generation", "git"].includes(entry?.channel) ? entry.channel : "studio",
      severity: ["info", "warning", "error"].includes(entry?.severity) ? entry.severity : "info",
      message,
    });
  }
  if (logEntries.length > 2000) logEntries.splice(0, logEntries.length - 2000);
  if (!$("#logs-panel").classList.contains("hidden")) renderLogs();
}

function appendLog(text, { channel, severity } = {}) {
  const message = redactLogSecrets(String(text ?? "").trim());
  if (!message) return;
  const entry = {
    timestamp: Date.now(),
    channel: channel || inferLogChannel(message),
    severity: severity || inferLogSeverity(message),
    message,
  };
  addLogEntry(entry);
  if (!logPersistenceAvailable) return;

  logPersistenceChain = logPersistenceChain
    .then(() => logPersistenceAvailable ? invoke("append_studio_logs", { entries: [entry] }) : undefined)
    .catch((error) => {
      logPersistenceAvailable = false;
      addLogEntry({
        timestamp: Date.now(),
        channel: "studio",
        severity: "warning",
        message: `Persistent console logging failed: ${redactLogSecrets(String(error))}`,
      });
    });
}

function gitStagedChanges(snapshot = gitStatusSnapshot) {
  return (snapshot?.changes || []).filter((change) => change.index_status && change.index_status !== " " && change.index_status !== "?");
}

function gitCommitBlockReason() {
  if (!project) return "Open a UC project first.";
  if (gitStatusLoading) return "Wait for the Git status refresh to finish.";
  if (gitStatusError) return "Refresh Git status before committing.";
  if (!gitStatusSnapshot) return "Refresh Git status before committing.";
  if (gitStatusSnapshot.truncated) return "The status list is truncated. Reduce the change list and refresh before committing.";
  const staged = gitStagedChanges();
  if (!staged.length) return "Stage at least one path before committing.";
  if ((gitStatusSnapshot.changes || []).some((change) => change.state === "conflict")) {
    return "Resolve merge conflicts before committing.";
  }
  const dirtyPaths = staged
    .filter((change) => project.files?.includes(change.path) && documents.get(`source:${change.path}`)?.dirty)
    .map((change) => change.path);
  if (dirtyPaths.length) return `Save or discard staged UC source edits first: ${dirtyPaths.join(", ")}`;
  return "";
}

function gitBranchChangeBlockReason() {
  if (!project) return "Open a UC project first.";
  if (gitBranchesLoading) return "Wait for the local branch list to finish loading.";
  if (!gitBranchesSnapshot) return "Load the local branch list before changing branches.";
  const status = gitBranchesSnapshot.status;
  if (status.truncated) return "The Git status list is truncated. Reduce the change list and refresh first.";
  if (status.changes.length) return "Commit or discard all tracked and untracked changes before changing branches.";
  const dirtyPaths = [...documents.values()]
    .filter((entry) => entry.kind === "source" && entry.dirty)
    .map((entry) => entry.path);
  if (dirtyPaths.length) return `Save or discard unsaved UC buffers first: ${dirtyPaths.join(", ")}`;
  return "";
}

function gitBranchMergeBlockReason(branch) {
  const blockReason = gitBranchChangeBlockReason();
  if (blockReason) return blockReason;
  const status = gitBranchesSnapshot.status;
  if (!status.branch) return "Check out a local branch before merging another branch.";
  if (branch === status.branch) return "The active branch cannot be merged into itself.";
  if (!gitBranchReviewedHead(branch)) return "The branch commit could not be reviewed; refresh the branch list.";
  return "";
}

function gitBranchDeleteBlockReason(branch) {
  const blockReason = gitBranchChangeBlockReason();
  if (blockReason) return blockReason;
  if (branch === gitBranchesSnapshot.status.branch) return "The active branch cannot be deleted.";
  if (!gitBranchReviewedHead(branch)) return "The branch commit could not be reviewed; refresh the branch list.";
  return "";
}

function gitBranchReviewedHead(branch) {
  return gitBranchesSnapshot?.branch_heads?.find((reference) => reference.name === branch)?.head || null;
}

function renderGitBranches() {
  const host = $("#git-branches-entries");
  host.replaceChildren();
  const summary = $("#git-branches-summary");
  const actionNote = $("#git-branches-action-note");
  const errorHost = $("#git-branches-error");
  errorHost.textContent = gitBranchesError || "";
  errorHost.classList.toggle("hidden", !gitBranchesError);

  if (gitBranchesLoading) {
    setLabel(summary, "Loading local branches…");
    actionNote.textContent = "";
    const loading = document.createElement("div");
    loading.className = "empty-state compact";
    setLabel(loading, "Reading local branch references…");
    host.append(loading);
  } else if (!gitBranchesSnapshot) {
    summary.textContent = gitBranchesError ? "Local branches unavailable." : "Refresh the local branch list.";
    actionNote.textContent = "";
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    empty.textContent = gitBranchesError || "Choose Branches to load local references.";
    host.append(empty);
  } else {
    const status = gitBranchesSnapshot.status;
    const current = status.branch || (status.head ? `Detached HEAD ${status.head.slice(0, 12)}` : "Unborn HEAD");
    summary.textContent = `${current} · ${gitBranchesSnapshot.branches.length} local branch${gitBranchesSnapshot.branches.length === 1 ? "" : "es"}`;
    const blockReason = gitBranchChangeBlockReason();
    actionNote.textContent = blockReason || "The worktree is clean. Switch branches, fast-forward merge, or safely delete a merged branch.";
    if (!gitBranchesSnapshot.branches.length) {
      const empty = document.createElement("div");
      empty.className = "empty-state compact";
      setLabel(empty, "No local branches yet. Create a branch from the current commit below.");
      host.append(empty);
    }
    for (const branch of gitBranchesSnapshot.branches) {
      const row = document.createElement("div");
      row.className = "git-branch-row";
      const name = document.createElement("span");
      name.className = "git-branch-name";
      name.textContent = branch;
      row.append(name);
      if (branch === status.branch) {
        const active = document.createElement("span");
        active.className = "git-branch-active";
        setLabel(active, "Current");
        row.append(active);
      } else {
        const actions = document.createElement("div");
        actions.className = "git-branch-actions";
        const switchButton = document.createElement("button");
        switchButton.className = "button button-quiet";
        switchButton.type = "button";
        setLabel(switchButton, "Switch");
        switchButton.disabled = actionBusy || Boolean(blockReason);
        switchButton.title = blockReason || `Switch to ${branch}`;
        switchButton.addEventListener("click", () => { void runGitBranchOperation("git_switch_branch", branch); });
        actions.append(switchButton);
        const mergeButton = document.createElement("button");
        mergeButton.className = "button button-quiet";
        mergeButton.type = "button";
        setLabel(mergeButton, "Merge FF");
        const mergeBlockReason = gitBranchMergeBlockReason(branch);
        mergeButton.disabled = actionBusy || Boolean(mergeBlockReason);
        mergeButton.title = mergeBlockReason || `Fast-forward merge ${branch} into ${status.branch}`;
        mergeButton.addEventListener("click", () => { void runGitBranchMerge(branch, gitBranchReviewedHead(branch)); });
        actions.append(mergeButton);
        const deleteButton = document.createElement("button");
        deleteButton.className = "button button-danger";
        deleteButton.type = "button";
        setLabel(deleteButton, "Delete");
        const deleteBlockReason = gitBranchDeleteBlockReason(branch);
        deleteButton.disabled = actionBusy || Boolean(deleteBlockReason);
        deleteButton.title = deleteBlockReason || `Safely delete merged branch ${branch}`;
        deleteButton.addEventListener("click", () => requestDeleteGitBranch(branch));
        actions.append(deleteButton);
        row.append(actions);
      }
      host.append(row);
    }
  }

  const blocked = actionBusy || Boolean(gitBranchChangeBlockReason());
  $("#git-branch-name").disabled = blocked;
  $("#git-branch-create").disabled = blocked;
  $("#git-branch-create").title = gitBranchChangeBlockReason() || "Create and switch to a new local branch.";
  $("#git-branches-close").disabled = actionBusy;
}

async function openGitBranches() {
  if (!project || actionBusy || gitBranchesLoading) return;
  const workspaceRoot = project.root;
  gitBranchesSnapshot = null;
  gitBranchesError = null;
  gitBranchesLoading = true;
  $("#git-branches-dialog").showModal();
  renderGitBranches();
  try {
    const snapshot = await invoke("git_branches");
    if (project?.root !== workspaceRoot) return;
    gitBranchesSnapshot = snapshot;
    gitStatusSnapshot = snapshot.status;
    gitStatusError = null;
    for (const warning of snapshot.warnings || []) {
      appendLog(warning, { channel: "git", severity: "warning" });
    }
  } catch (error) {
    if (project?.root !== workspaceRoot) return;
    gitBranchesSnapshot = null;
    gitBranchesError = redactLogSecrets(String(error));
  } finally {
    if (project?.root === workspaceRoot) {
      gitBranchesLoading = false;
      renderGitBranches();
      renderGitStatus();
    }
  }
}

function renderGitTags() {
  const host = $("#git-tags-entries");
  host.replaceChildren();
  const status = gitTagsSnapshot?.status;
  const headLabel = status?.head ? status.head.slice(0, 12) : "Unborn HEAD";
  const branchLabel = status?.branch || "Detached HEAD";
  $("#git-tags-summary").textContent = gitTagsLoading
    ? "Loading local tags…"
    : gitTagsSnapshot
      ? `${branchLabel} · HEAD ${headLabel} · ${gitTagsSnapshot.tags.length} local tag${gitTagsSnapshot.tags.length === 1 ? "" : "s"}`
      : gitTagsError ? "Local tags unavailable." : "Refresh the local tag list.";
  $("#git-tags-error").textContent = gitTagsError || "";
  $("#git-tags-error").classList.toggle("hidden", !gitTagsError);

  if (gitTagsLoading) {
    const loading = document.createElement("div");
    loading.className = "empty-state compact";
    setLabel(loading, "Reading local tag references…");
    host.append(loading);
  } else if (!gitTagsSnapshot) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    empty.textContent = gitTagsError || "Choose Refresh to load local tags.";
    host.append(empty);
  } else if (!gitTagsSnapshot.tags.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    setLabel(empty, "No local tags yet.");
    host.append(empty);
  } else {
    for (const tag of gitTagsSnapshot.tags) {
      const row = document.createElement("article");
      row.className = "git-tag-row";
      const heading = document.createElement("div");
      heading.className = "git-tag-heading";
      const name = document.createElement("strong");
      name.textContent = tag.name;
      const type = document.createElement("span");
      type.textContent = tag.object_type === "tag" ? "Annotated" : "Lightweight";
      heading.append(name, type);
      const target = document.createElement("code");
      target.textContent = tag.target;
      row.append(heading, target);
      if (tag.annotation_subject) {
        const annotation = document.createElement("pre");
        annotation.className = "git-tag-annotation-preview";
        annotation.title = "Tag annotation subject";
        annotation.textContent = tag.annotation_subject;
        row.append(annotation);
      }
      host.append(row);
    }
  }

  const canCreate = Boolean(gitTagsSnapshot?.status?.head) && !gitTagsLoading && !actionBusy;
  $("#git-tag-name").disabled = !canCreate;
  $("#git-tag-annotation").disabled = !canCreate;
  $("#git-tag-create").disabled = !canCreate;
  $("#git-tag-create").title = gitTagsSnapshot?.status?.head
    ? "Create an annotated local tag at the reviewed HEAD."
    : "A tag requires an existing commit.";
  $("#git-tags-refresh").disabled = actionBusy || !project || gitTagsLoading;
  $("#git-tags-close").disabled = actionBusy;
}

async function openGitTags() {
  if (!project || actionBusy || gitTagsLoading) return;
  $("#git-tags-dialog").showModal();
  await refreshGitTags();
}

async function refreshGitTags() {
  if (!project || actionBusy || gitTagsLoading) return;
  const workspaceRoot = project.root;
  gitTagsSnapshot = null;
  gitTagsError = null;
  gitTagsLoading = true;
  renderGitTags();
  try {
    const snapshot = await invoke("git_tags");
    if (project?.root !== workspaceRoot) return;
    gitTagsSnapshot = snapshot;
    gitStatusSnapshot = snapshot.status;
    gitStatusError = null;
  } catch (error) {
    if (project?.root !== workspaceRoot) return;
    gitTagsSnapshot = null;
    gitTagsError = redactLogSecrets(String(error));
  } finally {
    if (project?.root === workspaceRoot) {
      gitTagsLoading = false;
      renderGitTags();
      renderGitStatus();
    }
  }
}

async function createGitTag(event) {
  event.preventDefault();
  if (!project || actionBusy || !gitTagsSnapshot?.status?.head) return;
  const review = gitTagsSnapshot;
  const workspaceRoot = project.root;
  const name = $("#git-tag-name").value;
  const annotation = $("#git-tag-annotation").value;
  gitTagsError = null;
  setBusy(true, `Creating local tag ${name}…`);
  renderGitTags();
  try {
    const report = await invoke("git_create_annotated_tag", {
      name,
      annotation,
      expectedBranch: review.status.branch,
      expectedHead: review.status.head,
    });
    if (project?.root !== workspaceRoot) return;
    gitTagsSnapshot = report.tags;
    gitTagsError = report.tags ? null : (report.warnings || []).join("\n") || "The tag was created, but the tag list could not be refreshed. Choose Refresh to inspect it.";
    if (report.tags?.status) {
      gitStatusSnapshot = report.tags.status;
      gitStatusError = null;
    }
    for (const warning of report.warnings || []) {
      appendLog(warning, { channel: "git", severity: "warning" });
    }
    $("#git-tag-name").value = "";
    $("#git-tag-annotation").value = "";
    appendLog(`Created local annotated tag ${name} at ${review.status.head.slice(0, 12)}.`, { channel: "git" });
    showToast(`Created tag ${name}.`, "success");
  } catch (error) {
    gitTagsError = redactLogSecrets(String(error));
    appendLog(`Git tag creation failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitTagsError, "error");
  } finally {
    setBusy(false);
    renderGitTags();
    renderGitStatus();
  }
}

function gitStashDirtySourcePaths() {
  return [...documents.values()]
    .filter((entry) => entry.kind === "source" && entry.dirty)
    .map((entry) => entry.path);
}

function gitStashCreateBlockReason() {
  if (!project) return "Open a UC project first.";
  if (gitStashesLoading) return "Wait for the local stash list to finish loading.";
  if (!gitStashesSnapshot) return "Load the stash list before creating a stash.";
  const status = gitStashesSnapshot.status;
  if (status.truncated) return "The Git change list is truncated. Reduce the change list and refresh first.";
  if (!status.head) return "A repository commit is required before creating a stash.";
  if (!status.changes.length) return "There are no local changes to stash.";
  if (status.changes.some((change) => change.state === "conflict")) return "Resolve merge conflicts before creating a stash.";
  if (status.changes.some((change) => change.path === "uc.project" && change.state === "untracked")) return "Commit or stage the untracked uc.project manifest before creating a stash.";
  const dirtyPaths = gitStashDirtySourcePaths();
  if (dirtyPaths.length) return `Save or discard unsaved UC buffers, then refresh Stashes: ${dirtyPaths.join(", ")}`;
  return "";
}

function gitStashApplyBlockReason() {
  if (!project) return "Open a UC project first.";
  if (gitStashesLoading) return "Wait for the local stash list to finish loading.";
  if (!gitStashesSnapshot) return "Refresh the stash list before applying a stash.";
  const status = gitStashesSnapshot.status;
  if (status.truncated) return "The Git change list is truncated. Reduce the change list and refresh first.";
  if (status.changes.length) return "Commit, stash, or discard all local changes before applying a stash.";
  const dirtyPaths = gitStashDirtySourcePaths();
  if (dirtyPaths.length) return `Save or discard unsaved UC buffers before applying a stash: ${dirtyPaths.join(", ")}`;
  return "";
}

function renderGitStashes() {
  const changesHost = $("#git-stash-changes");
  const entriesHost = $("#git-stashes-entries");
  changesHost.replaceChildren();
  entriesHost.replaceChildren();
  const status = gitStashesSnapshot?.status;
  const current = status?.branch || "Detached HEAD";
  const headLabel = status?.head ? status.head.slice(0, 12) : "Unborn HEAD";
  $("#git-stashes-summary").textContent = gitStashesLoading
    ? "Loading local stashes…"
    : gitStashesSnapshot
      ? `${current} · HEAD ${headLabel} · ${gitStashesSnapshot.stashes.length} stash${gitStashesSnapshot.stashes.length === 1 ? "" : "es"}`
      : gitStashesError ? "Local stashes unavailable." : "Refresh the local stash list.";
  $("#git-stashes-error").textContent = gitStashesError || "";
  $("#git-stashes-error").classList.toggle("hidden", !gitStashesError);

  if (gitStashesLoading || !gitStashesSnapshot) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    empty.textContent = gitStashesLoading ? "Reading local stash entries…" : gitStashesError || "Choose Refresh to load local stashes.";
    changesHost.append(empty);
    entriesHost.append(empty.cloneNode(true));
  } else {
    const changes = gitStashesSnapshot.status.changes;
    if (!changes.length) {
      const empty = document.createElement("div");
      empty.className = "empty-state compact";
      setLabel(empty, "No tracked or untracked changes to stash.");
      changesHost.append(empty);
    } else {
      for (const change of changes) {
        const row = document.createElement("div");
        row.className = "git-stash-change-row";
        const code = document.createElement("code");
        code.textContent = `${change.index_status}${change.worktree_status}`;
        const path = document.createElement("span");
        path.textContent = change.path;
        row.append(code, path);
        if (change.previous_path) {
          const previous = document.createElement("small");
          previous.textContent = `from ${change.previous_path}`;
          row.append(previous);
        }
        changesHost.append(row);
      }
      if (gitStashesSnapshot.status.truncated) {
        const note = document.createElement("p");
        note.className = "git-truncation-note";
        note.textContent = `The list is truncated at ${changes.length} paths; refresh after reducing the change set.`;
        changesHost.append(note);
      }
    }

    const applyBlockReason = gitStashApplyBlockReason();
    if (!gitStashesSnapshot.stashes.length) {
      const empty = document.createElement("div");
      empty.className = "empty-state compact";
      setLabel(empty, "No local stashes yet.");
      entriesHost.append(empty);
    }
    for (const stash of gitStashesSnapshot.stashes) {
      const row = document.createElement("article");
      row.className = "git-stash-row";
      const summary = document.createElement("div");
      summary.className = "git-stash-row-summary";
      const selector = document.createElement("code");
      selector.textContent = stash.selector;
      const subject = document.createElement("span");
      subject.textContent = stash.subject || "(no stash description)";
      const hash = document.createElement("code");
      hash.className = "git-stash-hash";
      hash.textContent = stash.hash.slice(0, 12);
      hash.title = stash.hash;
      summary.append(selector, subject, hash);
      const actions = document.createElement("div");
      actions.className = "git-stash-actions";
      const apply = document.createElement("button");
      apply.className = "button button-quiet";
      apply.type = "button";
      setLabel(apply, "Apply");
      apply.disabled = actionBusy || Boolean(applyBlockReason);
      apply.title = applyBlockReason || `Apply ${stash.selector} and keep it in the stash list.`;
      apply.addEventListener("click", () => { void applyGitStash(stash); });
      const drop = document.createElement("button");
      drop.className = "button button-danger";
      drop.type = "button";
      setLabel(drop, "Drop");
      drop.disabled = actionBusy;
      drop.title = `Remove ${stash.selector} from the local stash list.`;
      drop.addEventListener("click", () => requestDropGitStash(stash));
      actions.append(apply, drop);
      row.append(summary, actions);
      entriesHost.append(row);
    }
  }

  const createBlockReason = gitStashCreateBlockReason();
  $("#git-stash-message").disabled = actionBusy || Boolean(createBlockReason);
  $("#git-stash-create").disabled = actionBusy || Boolean(createBlockReason);
  $("#git-stash-create").title = createBlockReason || "Save the reviewed tracked and untracked changes to a local stash.";
  $("#git-stashes-refresh").disabled = actionBusy || !project || gitStashesLoading;
  $("#git-stashes-close").disabled = actionBusy;
}

async function openGitStashes() {
  if (!project || actionBusy || gitStashesLoading) return;
  $("#git-stashes-dialog").showModal();
  await refreshGitStashes();
}

async function refreshGitStashes() {
  if (!project || actionBusy || gitStashesLoading) return;
  const workspaceRoot = project.root;
  gitStashesSnapshot = null;
  gitStashesError = null;
  gitStashesLoading = true;
  renderGitStashes();
  try {
    const snapshot = await invoke("git_stashes");
    if (project?.root !== workspaceRoot) return;
    gitStashesSnapshot = snapshot;
    gitStatusSnapshot = snapshot.status;
    gitStatusError = null;
  } catch (error) {
    if (project?.root !== workspaceRoot) return;
    gitStashesSnapshot = null;
    gitStashesError = redactLogSecrets(String(error));
  } finally {
    if (project?.root === workspaceRoot) {
      gitStashesLoading = false;
      renderGitStashes();
      renderGitStatus();
    }
  }
}

async function createGitStash(event) {
  event.preventDefault();
  if (!project || actionBusy) return;
  const blockReason = gitStashCreateBlockReason();
  if (blockReason) {
    showToast(blockReason, "warning");
    return;
  }
  const review = gitStashesSnapshot;
  const workspaceRoot = project.root;
  const message = $("#git-stash-message").value;
  setBusy(true, "Creating local stash…");
  renderGitStashes();
  try {
    const report = await invoke("git_create_stash", {
      message,
      expectedBranch: review.status.branch,
      expectedHead: review.status.head,
      expectedChanges: review.status.changes,
    });
    if (project?.root !== workspaceRoot) return;
    gitStashesSnapshot = report.stashes;
    gitStashesError = report.stashes ? null : (report.warnings || []).join("\n") || "Stash was created, but the list could not be refreshed. Choose Refresh to inspect it.";
    if (report.stashes?.status) {
      gitStatusSnapshot = report.stashes.status;
      gitStatusError = null;
    }
    if (report.project) {
      for (const warning of await reloadOpenDocumentsAfterGitChange(report.project, "Stash created")) {
        appendLog(warning, { channel: "git", severity: "warning" });
      }
    }
    for (const warning of report.warnings || []) appendLog(warning, { channel: "git", severity: "warning" });
    $("#git-stash-message").value = "";
    appendLog("Created a local Git stash including untracked files.", { channel: "git" });
    showToast("Created local stash.", "success");
  } catch (error) {
    gitStashesError = redactLogSecrets(String(error));
    appendLog(`Git stash creation failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitStashesError, "error");
  } finally {
    setBusy(false);
    renderGitStashes();
    renderGitStatus();
  }
}

async function applyGitStash(stash) {
  if (!project || actionBusy || !stash) return;
  const blockReason = gitStashApplyBlockReason();
  if (blockReason) {
    showToast(blockReason, "warning");
    return;
  }
  const review = gitStashesSnapshot;
  const workspaceRoot = project.root;
  setBusy(true, `Applying ${stash.selector}…`);
  renderGitStashes();
  try {
    const report = await invoke("git_apply_stash", {
      selector: stash.selector,
      expectedHash: stash.hash,
      expectedBranch: review.status.branch,
      expectedHead: review.status.head,
    });
    if (project?.root !== workspaceRoot) return;
    gitStashesSnapshot = report.stashes;
    gitStashesError = report.stashes ? null : (report.warnings || []).join("\n") || "Git finished applying the stash, but the list could not be refreshed.";
    if (report.stashes?.status) {
      gitStatusSnapshot = report.stashes.status;
      gitStatusError = null;
    }
    if (report.project) {
      const description = report.applied ? "Stash applied" : "Stash application attempted";
      for (const warning of await reloadOpenDocumentsAfterGitChange(report.project, description)) {
        appendLog(warning, { channel: "git", severity: "warning" });
      }
    }
    for (const warning of report.warnings || []) appendLog(warning, { channel: "git", severity: "warning" });
    if (report.applied) {
      appendLog(`Applied ${stash.selector} and kept it in the local stash list.`, { channel: "git" });
      showToast(`Applied ${stash.selector}; stash retained.`, "success");
    } else {
      const detail = report.details || `Git could not cleanly apply ${stash.selector}.`;
      gitStashesError = detail;
      appendLog(`Git stash apply needs attention: ${detail}`, { channel: "git", severity: "warning" });
      showToast(detail, "warning");
    }
  } catch (error) {
    gitStashesError = redactLogSecrets(String(error));
    appendLog(`Git stash apply failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitStashesError, "error");
  } finally {
    setBusy(false);
    renderGitStashes();
    renderGitStatus();
  }
}

function requestDropGitStash(stash) {
  if (!stash || actionBusy) return;
  pendingGitStashDrop = stash;
  $("#git-stash-drop-ref").textContent = `${stash.selector} · ${stash.hash}`;
  $("#git-stash-drop-subject").textContent = stash.subject || "(no stash description)";
  $("#git-stash-drop-dialog").showModal();
  updateActions();
}

async function dropGitStash(event) {
  event.preventDefault();
  if (!project || actionBusy || !pendingGitStashDrop || !gitStashesSnapshot) return;
  const stash = pendingGitStashDrop;
  const review = gitStashesSnapshot;
  const workspaceRoot = project.root;
  setBusy(true, `Dropping ${stash.selector}…`);
  try {
    const report = await invoke("git_drop_stash", {
      selector: stash.selector,
      expectedHash: stash.hash,
      expectedBranch: review.status.branch,
      expectedHead: review.status.head,
    });
    if (project?.root !== workspaceRoot) return;
    gitStashesSnapshot = report.stashes;
    gitStashesError = report.stashes ? null : (report.warnings || []).join("\n") || "Stash was dropped, but the list could not be refreshed.";
    if (report.stashes?.status) {
      gitStatusSnapshot = report.stashes.status;
      gitStatusError = null;
    }
    for (const warning of report.warnings || []) appendLog(warning, { channel: "git", severity: "warning" });
    appendLog(`Dropped local stash ${stash.selector}.`, { channel: "git" });
    showToast(`Dropped ${stash.selector}.`, "success");
  } catch (error) {
    gitStashesError = redactLogSecrets(String(error));
    appendLog(`Git stash drop failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitStashesError, "error");
  } finally {
    pendingGitStashDrop = null;
    $("#git-stash-drop-dialog").close();
    setBusy(false);
    renderGitStashes();
    renderGitStatus();
  }
}

async function runGitBranchOperation(command, branch) {
  if (!project || actionBusy) return;
  const blockReason = gitBranchChangeBlockReason();
  if (blockReason) {
    showToast(blockReason, "warning");
    return;
  }
  const review = gitBranchesSnapshot;
  const workspaceRoot = project.root;
  setBusy(true, command === "git_switch_branch" ? `Switching to ${branch}…` : `Creating branch ${branch}…`);
  renderGitBranches();
  try {
    const report = await invoke(command, {
      branch,
      expectedBranch: review.status.branch,
      expectedHead: review.status.head,
    });
    if (project?.root !== workspaceRoot) return;
    if (command === "git_switch_branch") {
      if (report.branches) {
        gitBranchesSnapshot = report.branches;
        gitStatusSnapshot = report.branches.status;
        gitStatusError = null;
        gitBranchesError = null;
      } else {
        gitBranchesSnapshot = null;
        gitBranchesError = (report.warnings || []).join("\n") || "The branch changed. Close and reopen the branch list to refresh it.";
        gitStatusSnapshot = null;
        gitStatusError = "The branch changed. Refresh Git status before continuing.";
      }
      const reloadWarnings = await reloadOpenDocumentsAfterGitChange(report.project, "Branch changed");
      for (const warning of reloadWarnings) {
        appendLog(warning, { channel: "git", severity: "warning" });
      }
      appendLog(`Switched to local branch ${branch}.`, { channel: "git" });
      showToast(`Switched to ${branch}.`, "success");
    } else {
      if (report.branches) {
        gitBranchesSnapshot = report.branches;
        gitStatusSnapshot = report.branches.status;
        gitStatusError = null;
        gitBranchesError = null;
      } else {
        gitBranchesSnapshot = null;
        gitBranchesError = (report.warnings || []).join("\n") || "The branch was created and checked out. Close and reopen the branch list to refresh it.";
        gitStatusSnapshot = null;
        gitStatusError = "The branch was created and checked out. Refresh Git status to continue.";
      }
      $("#git-branch-name").value = "";
      appendLog(`Created and switched to local branch ${branch}.`, { channel: "git" });
      showToast(`Created and switched to ${branch}.`, "success");
    }
    for (const warning of report.warnings || []) {
      appendLog(warning, { channel: "git", severity: "warning" });
    }
  } catch (error) {
    gitBranchesError = redactLogSecrets(String(error));
    appendLog(`Git branch action failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitBranchesError, "error");
  } finally {
    setBusy(false);
    renderGitStatus();
    renderGitBranches();
  }
}

async function runGitBranchMerge(branch, targetHead) {
  if (!project || actionBusy) return;
  const blockReason = gitBranchMergeBlockReason(branch);
  if (blockReason) {
    showToast(blockReason, "warning");
    return;
  }
  const review = gitBranchesSnapshot;
  const workspaceRoot = project.root;
  setBusy(true, `Fast-forward merging ${branch}…`);
  renderGitBranches();
  try {
    const report = await invoke("git_merge_branch_fast_forward", {
      branch,
      expectedBranch: review.status.branch,
      expectedHead: review.status.head,
      expectedTargetHead: targetHead,
    });
    if (project?.root !== workspaceRoot) return;
    if (report.branches) {
      gitBranchesSnapshot = report.branches;
      gitStatusSnapshot = report.branches.status;
      gitStatusError = null;
      gitBranchesError = null;
    } else {
      gitBranchesSnapshot = null;
      gitBranchesError = (report.warnings || []).join("\n") || "The merge completed. Refresh local branches to load the updated state.";
      gitStatusSnapshot = null;
      gitStatusError = "The merge completed. Refresh Git status to continue.";
    }
    if (report.project) {
      for (const warning of await reloadOpenDocumentsAfterGitChange(
        report.project,
        report.fast_forwarded ? "Fast-forward merge completed" : "Branch already at the selected commit",
      )) {
        appendLog(warning, { channel: "git", severity: "warning" });
      }
    } else {
      appendLog("Local branch merge completed, but UC Studio could not reload the project; close and reopen the workspace.", { channel: "git", severity: "warning" });
    }
    for (const warning of report.warnings || []) appendLog(warning, { channel: "git", severity: "warning" });
    if (report.fast_forwarded) {
      appendLog(`Fast-forward merged local branch ${branch}.`, { channel: "git" });
      showToast(report.project ? `Fast-forward merged ${branch}.` : `Merged ${branch}; reopen the workspace to refresh its views.`, report.project ? "success" : "warning");
    } else {
      appendLog(`Local branch ${branch} already pointed to the current commit.`, { channel: "git" });
      showToast(report.project ? `${branch} is already at the current commit.` : `Merge complete; reopen the workspace to refresh its views.`, report.project ? "info" : "warning");
    }
  } catch (error) {
    gitBranchesError = redactLogSecrets(String(error));
    appendLog(`Local fast-forward merge failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitBranchesError, "error");
  } finally {
    setBusy(false);
    renderGitStatus();
    renderGitBranches();
  }
}

function requestDeleteGitBranch(branch) {
  if (!project || actionBusy) return;
  const blockReason = gitBranchDeleteBlockReason(branch);
  if (blockReason) {
    showToast(blockReason, "warning");
    return;
  }
  const head = gitBranchReviewedHead(branch);
  if (!head) {
    showToast("The branch commit could not be reviewed; refresh the branch list.", "warning");
    return;
  }
  pendingGitBranchDelete = { branch, head };
  $("#git-branch-delete-ref").textContent = `${branch} · ${head}`;
  $("#git-branch-delete-dialog").showModal();
  updateActions();
}

async function deleteGitBranch(event) {
  event.preventDefault();
  if (!project || actionBusy || !pendingGitBranchDelete || !gitBranchesSnapshot) return;
  const blockReason = gitBranchDeleteBlockReason(pendingGitBranchDelete.branch);
  if (blockReason) {
    showToast(blockReason, "warning");
    return;
  }
  const pending = pendingGitBranchDelete;
  const review = gitBranchesSnapshot;
  const workspaceRoot = project.root;
  setBusy(true, `Deleting local branch ${pending.branch}…`);
  try {
    const report = await invoke("git_delete_merged_branch", {
      branch: pending.branch,
      expectedBranch: review.status.branch,
      expectedHead: review.status.head,
      expectedTargetHead: pending.head,
    });
    if (project?.root !== workspaceRoot) return;
    if (report.branches) {
      gitBranchesSnapshot = report.branches;
      gitStatusSnapshot = report.branches.status;
      gitStatusError = null;
      gitBranchesError = null;
    } else {
      gitBranchesSnapshot = null;
      gitBranchesError = (report.warnings || []).join("\n") || "The branch was deleted. Refresh local branches to load the updated state.";
      gitStatusSnapshot = null;
      gitStatusError = "The branch was deleted. Refresh Git status to continue.";
    }
    for (const warning of report.warnings || []) appendLog(warning, { channel: "git", severity: "warning" });
    appendLog(`Deleted merged local branch ${pending.branch}.`, { channel: "git" });
    showToast(report.branches ? `Deleted ${pending.branch}.` : `Deleted ${pending.branch}; refresh Git status to continue.`, report.branches ? "success" : "warning");
  } catch (error) {
    gitBranchesError = redactLogSecrets(String(error));
    appendLog(`Local branch deletion failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitBranchesError, "error");
  } finally {
    pendingGitBranchDelete = null;
    $("#git-branch-delete-dialog").close();
    setBusy(false);
    renderGitStatus();
    renderGitBranches();
  }
}

async function reloadOpenDocumentsAfterGitChange(snapshot, changeDescription) {
  const previousDocuments = [...documents.values()];
  const previousActiveKey = activeKey;
  const refreshed = await Promise.all(previousDocuments.map(async (entry) => {
    if (entry.kind === "source") {
      if (!snapshot.files.includes(entry.path)) return { entry: null, warning: null };
      try {
        const text = await invoke("read_source", { relativePath: entry.path });
        return { entry: new SourceDocument(entry.path, text), warning: null };
      } catch (error) {
        return { entry: null, warning: `Closed ${entry.path} after ${changeDescription.toLowerCase()} because it could not be reloaded: ${String(error)}` };
      }
    }
    const output = snapshot.outputs.find((candidate) => candidate.path === entry.path);
    return output
      ? { entry: { ...entry, target: previewTarget(output, snapshot.target), text: output.contents || "", dirty: false }, warning: null }
      : { entry: null, warning: null };
  }));

  const warnings = refreshed.map((item) => item.warning).filter(Boolean);
  closedTabs.clear();
  documents.clear();
  for (const item of refreshed) {
    if (item.entry) documents.set(item.entry.key, item.entry);
  }
  project = snapshot;
  activeKey = documents.has(previousActiveKey) ? previousActiveKey : documents.keys().next().value || null;
  renderProject(snapshot);
  clearReferenceResults();
  clearLiveDiagnostics();
  agentProposalPath = null;
  agentPreviewResult = null;
  agentAcceptedPaths.clear();
  agentReviewError = `${changeDescription}. Load and review a fresh proposal.`;
  agentReviewNotice = null;
  agentAuditResult = null;
  agentAuditError = null;
  agentAuditLoading = false;
  renderAgentReview();
  if (activeKey) {
    activateDocument(activeKey);
  } else {
    if (editorView) editorView.destroy();
    editorView = null;
    editorHost.replaceChildren();
    const empty = document.createElement("div");
    empty.className = "empty-state";
    setLabel(empty, "Choose a source or generated preview from the project tree.");
    editorHost.append(empty);
    $("#active-path").textContent = "";
    setLabel($("#dirty-indicator"), "");
    renderFileTabs();
    updateActions();
  }
  scheduleWorkspaceSessionSave();
  return warnings;
}

function renderGitStatus() {
  const host = $("#git-status-entries");
  const changeCount = Number(gitStatusSnapshot?.change_count) || 0;
  $("#git-count").textContent = String(changeCount);
  $("#git-init").disabled = actionBusy || !project || gitStatusLoading || Boolean(gitStatusSnapshot);
  $("#git-init").title = gitStatusSnapshot
    ? "This project already has a Git repository."
    : "Create a local Git repository in this project folder if no repository already exists.";
  $("#git-refresh").disabled = actionBusy || !project || gitStatusLoading;
  $("#git-branches").disabled = actionBusy || !project || gitBranchesLoading;
  $("#git-tags").disabled = actionBusy || !project || gitTagsLoading;
  $("#git-stashes").disabled = actionBusy || !project || gitStashesLoading;
  const commitBlockReason = gitCommitBlockReason();
  $("#git-commit").disabled = actionBusy || Boolean(commitBlockReason);
  $("#git-commit").title = commitBlockReason || "Review and commit only the staged paths.";

  if (gitStatusLoading) {
    setLabel($("#git-summary"), "Checking local Git status…");
  } else if (gitStatusError) {
    setLabel($("#git-summary"), "Git status unavailable");
  } else if (gitStatusSnapshot) {
    const branch = gitStatusSnapshot.branch ? `Branch ${gitStatusSnapshot.branch}` : "Detached HEAD";
    $("#git-summary").textContent = `${branch} · ${changeCount} change${changeCount === 1 ? "" : "s"}`;
  } else {
    setLabel($("#git-summary"), project ? "Refresh to inspect local Git status." : "No project open");
  }

  host.replaceChildren();
  if (gitStatusError) {
    const error = document.createElement("div");
    error.className = "empty-state compact git-error";
    error.textContent = gitStatusError;
    host.append(error);
    return;
  }
  if (!gitStatusSnapshot) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    empty.textContent = project ? "Choose Refresh to check this local repository." : "Open a project, then refresh Git status.";
    host.append(empty);
    return;
  }
  if (!gitStatusSnapshot.changes.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    setLabel(empty, "Working tree clean.");
    host.append(empty);
    return;
  }

  const labels = { uc: "UC source", generated: "Generated", config: "Project configuration", native: "Native and other files" };
  for (const category of ["uc", "generated", "config", "native"]) {
    const changes = gitStatusSnapshot.changes.filter((change) => change.category === category);
    if (!changes.length) continue;
    const group = document.createElement("section");
    group.className = `git-change-group ${category}`;
    const heading = document.createElement("h3");
    heading.textContent = `${labels[category]} · ${changes.length}`;
    group.append(heading);
    for (const change of changes) {
      const row = document.createElement("div");
      row.className = `git-change-row ${change.state}`;
      const code = document.createElement("span");
      code.className = `git-change-code ${change.state}`;
      code.textContent = `${change.index_status}${change.worktree_status}`;
      const details = document.createElement("div");
      details.className = "git-change-details";
      const path = project?.files?.includes(change.path) ? document.createElement("button") : document.createElement("span");
      path.className = project?.files?.includes(change.path) ? "git-file-link" : "git-change-path";
      path.textContent = change.path;
      if (path.tagName === "BUTTON") {
        path.type = "button";
        path.addEventListener("click", () => { void openSource(change.path); });
      }
      details.append(path);
      if (change.previous_path) {
        const previous = document.createElement("span");
        previous.className = "git-change-previous";
        previous.textContent = `from ${change.previous_path}`;
        details.append(previous);
      }
      const actions = document.createElement("div");
      actions.className = "git-change-actions";
      const diffButton = document.createElement("button");
      diffButton.className = "git-diff-button";
      diffButton.type = "button";
      diffButton.textContent = "Diff";
      diffButton.setAttribute("aria-label", "View Git diff for " + change.path);
      diffButton.addEventListener("click", () => { void openGitDiff(change); });
      actions.append(diffButton);
      const blameButton = document.createElement("button");
      blameButton.className = "git-stage-button";
      blameButton.type = "button";
      blameButton.textContent = "Blame";
      blameButton.setAttribute("aria-label", "View Git blame for " + change.path);
      const blameAvailable = change.state === "modified" || change.state === "changed";
      blameButton.disabled = actionBusy || !blameAvailable;
      blameButton.title = blameAvailable ? "Show local line history" : "Blame needs a tracked file with committed history.";
      blameButton.addEventListener("click", () => { void openGitBlame(change); });
      actions.append(blameButton);
      const hasWorktreeChange = change.state === "untracked" || (change.worktree_status && change.worktree_status !== " ");
      const hasIndexChange = change.index_status && change.index_status !== " " && change.index_status !== "?";
      if (hasWorktreeChange) {
        const stageButton = document.createElement("button");
        stageButton.className = "git-stage-button";
        stageButton.type = "button";
        setLabel(stageButton, "Stage");
        stageButton.setAttribute("aria-label", "Stage " + change.path);
        stageButton.addEventListener("click", () => { void stageGitFile(change, true); });
        actions.append(stageButton);
      }
      if (hasIndexChange && change.state !== "conflict") {
        const unstageButton = document.createElement("button");
        unstageButton.className = "git-stage-button";
        unstageButton.type = "button";
        setLabel(unstageButton, "Unstage");
        unstageButton.setAttribute("aria-label", "Unstage " + change.path);
        unstageButton.addEventListener("click", () => { void stageGitFile(change, false); });
        actions.append(unstageButton);
      }
      row.append(code, details, actions);
      group.append(row);
    }
    host.append(group);
  }
  if (gitStatusSnapshot.truncated) {
    const note = document.createElement("div");
    note.className = "git-truncation-note";
    note.textContent = `Showing the first ${gitStatusSnapshot.changes.length} of ${changeCount} changes.`;
    host.append(note);
  }
}

async function refreshGitStatus() {
  if (!project || actionBusy || gitStatusLoading) return;
  const workspaceRoot = project.root;
  gitStatusLoading = true;
  gitStatusError = null;
  renderGitStatus();
  try {
    const snapshot = await invoke("git_status");
    if (project?.root !== workspaceRoot) return;
    gitStatusSnapshot = snapshot;
    gitStatusError = null;
    appendLog(`Git status refreshed: ${snapshot.change_count} change${snapshot.change_count === 1 ? "" : "s"}.`, { channel: "git" });
  } catch (error) {
    if (project?.root !== workspaceRoot) return;
    gitStatusSnapshot = null;
    gitStatusError = redactLogSecrets(String(error));
    appendLog(`Git status failed: ${String(error)}`, { channel: "git", severity: "warning" });
  } finally {
    if (project?.root === workspaceRoot) {
      gitStatusLoading = false;
      renderGitStatus();
    }
  }
}

async function initializeLocalGit(workspaceRoot) {
  const snapshot = await invoke("git_initialize_repository");
  if (project?.root !== workspaceRoot) return;
  gitStatusSnapshot = snapshot;
  gitStatusError = null;
  gitBranchesSnapshot = null;
  gitBranchesError = null;
  appendLog("Initialized a local Git repository in the UC project.", { channel: "git" });
}

async function initializeGitRepository() {
  if (!project || actionBusy || gitStatusLoading) return;
  if (gitStatusSnapshot) {
    showToast("This project already has a Git repository.", "info");
    return;
  }
  const workspaceRoot = project.root;
  setBusy(true, "Initializing local Git repository…");
  renderGitStatus();
  try {
    await initializeLocalGit(workspaceRoot);
    if (project?.root !== workspaceRoot) return;
    showToast("Initialized local Git. Files remain untracked until staged.", "success");
  } catch (error) {
    if (project?.root !== workspaceRoot) return;
    gitStatusSnapshot = null;
    gitStatusError = redactLogSecrets(String(error));
    appendLog(`Git initialization failed: ${String(error)}`, { channel: "git", severity: "warning" });
    showToast(gitStatusError, "error");
  } finally {
    if (project?.root === workspaceRoot) {
      setBusy(false);
      renderGitStatus();
    }
  }
}

async function openGitDiff(change) {
  if (!project || !change?.path) return;
  try {
    const snapshot = await invoke("git_diff", { relativePath: change.path });
    $("#git-diff-path").textContent = snapshot.path + " · " + snapshot.state;
    $("#git-diff-staged").textContent = snapshot.staged || "No staged diff.";
    $("#git-diff-unstaged").textContent = snapshot.unstaged
      || (snapshot.state === "untracked" ? "Untracked files have no Git patch until they are staged." : "No unstaged diff.");
    $("#git-diff-dialog").showModal();
  } catch (error) {
    showToast(String(error), "error");
  }
}

async function openGitBlame(change) {
  if (!project || !change?.path || actionBusy) return;
  const workspaceRoot = project.root;
  const host = $("#git-blame-entries");
  host.replaceChildren();
  const loading = document.createElement("div");
  loading.className = "empty-state compact";
  setLabel(loading, "Loading local line history…");
  host.append(loading);
  $("#git-blame-summary").textContent = change.path;
  $("#git-blame-dialog").showModal();
  try {
    const snapshot = await invoke("git_blame", { relativePath: change.path });
    if (project?.root !== workspaceRoot) return;
    $("#git-blame-summary").textContent = `${snapshot.path} · ${snapshot.lines.length} line${snapshot.lines.length === 1 ? "" : "s"}`;
    host.replaceChildren();
    if (!snapshot.lines.length) {
      const empty = document.createElement("div");
      empty.className = "empty-state compact";
      setLabel(empty, "This file has no lines to attribute.");
      host.append(empty);
      return;
    }
    for (const line of snapshot.lines) {
      const row = document.createElement("div");
      row.className = "git-blame-row";
      const number = document.createElement("code");
      number.className = "git-blame-line-number";
      number.textContent = String(line.line_number);
      const details = document.createElement("div");
      details.className = "git-blame-details";
      const author = document.createElement("span");
      author.className = "git-blame-author";
      author.textContent = line.committed ? line.author : "Not committed yet";
      const date = document.createElement("time");
      date.textContent = Number.isFinite(line.author_time_unix_seconds)
        ? new Date(line.author_time_unix_seconds * 1000).toLocaleDateString()
        : "Unknown date";
      const hash = document.createElement("code");
      hash.className = "git-blame-hash";
      hash.textContent = line.committed ? line.commit.slice(0, 12) : "working tree";
      hash.title = line.committed ? line.commit : "Uncommitted working-tree line";
      const summary = document.createElement("span");
      summary.className = "git-blame-commit-summary";
      summary.textContent = line.summary || "(no commit message)";
      const content = document.createElement("pre");
      content.className = "git-blame-content";
      content.textContent = line.content;
      details.append(author, date, hash, summary);
      row.append(number, details, content);
      host.append(row);
    }
  } catch (error) {
    if (project?.root !== workspaceRoot) return;
    host.replaceChildren();
    const failure = document.createElement("div");
    failure.className = "empty-state compact git-error";
    failure.textContent = String(error);
    host.append(failure);
  }
}

async function openGitHistory() {
  if (!project || actionBusy) return;
  $("#git-history-entries").replaceChildren();
  const loading = document.createElement("div");
  loading.className = "empty-state compact";
  setLabel(loading, "Loading local commit history…");
  $("#git-history-entries").append(loading);
  $("#git-history-dialog").showModal();
  try {
    const snapshot = await invoke("git_history");
    const host = $("#git-history-entries");
    host.replaceChildren();
    if (!snapshot.commits.length) {
      const empty = document.createElement("div");
      empty.className = "empty-state compact";
      setLabel(empty, "This repository has no commits yet.");
      host.append(empty);
      return;
    }
    for (const commit of snapshot.commits) {
      const row = document.createElement("div");
      row.className = "git-history-row";
      const hash = document.createElement("code");
      hash.textContent = commit.hash.slice(0, 12);
      const date = document.createElement("time");
      date.textContent = commit.date;
      const subject = document.createElement("span");
      subject.textContent = commit.subject || "(no subject)";
      row.append(hash, date, subject);
      host.append(row);
    }
  } catch (error) {
    const host = $("#git-history-entries");
    host.replaceChildren();
    const failure = document.createElement("div");
    failure.className = "empty-state compact";
    failure.textContent = String(error);
    host.append(failure);
  }
}

function openGitCommitDialog() {
  const blockReason = gitCommitBlockReason();
  if (blockReason) {
    showToast(blockReason, "warning");
    return;
  }
  const staged = gitStagedChanges();
  const paths = staged.map((change) => change.path).sort();
  const unstagedCount = staged.filter((change) => change.worktree_status && change.worktree_status !== " ").length;
  gitCommitReview = {
    root: project.root,
    branch: gitStatusSnapshot.branch,
    head: gitStatusSnapshot.head,
    paths,
  };
  const branch = gitStatusSnapshot.branch || "Detached HEAD";
  $("#git-commit-summary").textContent = `${paths.length} staged path${paths.length === 1 ? "" : "s"} on ${branch}.`
    + (unstagedCount ? ` ${unstagedCount} staged path${unstagedCount === 1 ? " also has" : "s also have"} unstaged edits; those edits will remain outside this commit.` : "");
  const fileList = $("#git-commit-files");
  fileList.replaceChildren();
  for (const change of staged) {
    const row = document.createElement("div");
    row.className = "git-commit-file";
    const status = document.createElement("code");
    status.textContent = `${change.index_status}${change.worktree_status}`;
    const path = document.createElement("span");
    path.textContent = change.previous_path ? `${change.path} ← ${change.previous_path}` : change.path;
    row.append(status, path);
    fileList.append(row);
  }
  $("#git-commit-message").value = "";
  $("#git-commit-error").textContent = "";
  $("#git-commit-error").classList.add("hidden");
  $("#git-commit-dialog").showModal();
  $("#git-commit-message").focus();
}

async function commitGitChanges(event) {
  event.preventDefault();
  const review = gitCommitReview;
  if (!review || actionBusy) return;
  if (project?.root !== review.root) {
    $("#git-commit-error").textContent = "The open project changed. Refresh Git status and review again.";
    $("#git-commit-error").classList.remove("hidden");
    return;
  }
  const dirtyPaths = review.paths.filter((path) => project.files?.includes(path) && documents.get(`source:${path}`)?.dirty);
  if (dirtyPaths.length) {
    $("#git-commit-error").textContent = `Save or discard staged UC source edits first: ${dirtyPaths.join(", ")}`;
    $("#git-commit-error").classList.remove("hidden");
    return;
  }
  $("#git-commit-error").textContent = "";
  $("#git-commit-error").classList.add("hidden");
  setBusy(true, "Creating local Git commit…");
  try {
    const report = await invoke("git_commit", {
      expectedStagedPaths: review.paths,
      expectedBranch: review.branch,
      expectedHead: review.head,
      message: $("#git-commit-message").value,
    });
    if (project?.root !== review.root) return;
    gitStatusSnapshot = report.status || null;
    gitStatusError = report.status ? null : "Commit created. Git status could not be refreshed; choose Refresh to inspect the repository.";
    $("#git-commit-dialog").close();
    gitCommitReview = null;
    renderGitStatus();
    const shortHash = report.hash ? report.hash.slice(0, 12) : "ID unavailable";
    appendLog(`Created local commit ${shortHash}: ${report.message}`, { channel: "git" });
    for (const warning of report.warnings || []) {
      appendLog(warning, { channel: "git", severity: "warning" });
    }
    showToast(report.hash ? `Created local commit ${shortHash}.` : "Created local commit.", "success");
  } catch (error) {
    const message = redactLogSecrets(String(error));
    $("#git-commit-error").textContent = message;
    $("#git-commit-error").classList.remove("hidden");
    appendLog(`Git commit failed: ${String(error)}`, { channel: "git", severity: "error" });
  } finally {
    setBusy(false);
    renderGitStatus();
  }
}

async function stageGitFile(change, stage) {
  if (!project || !change?.path || actionBusy) return;
  const documentEntry = documents.get("source:" + change.path);
  if (documentEntry?.dirty) {
    showToast("Save " + change.path + " before staging it.", "warning");
    return;
  }
  const operation = stage ? "Staging " : "Unstaging ";
  setBusy(true, operation + change.path + "…");
  try {
    gitStatusSnapshot = await invoke("git_stage_file", { relativePath: change.path, stage });
    gitStatusError = null;
    renderGitStatus();
    appendLog(operation + change.path + ".", { channel: "git" });
    showToast((stage ? "Staged " : "Unstaged ") + change.path + ".", "success");
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
    renderGitStatus();
  }
}

function latestUndoAuditRecord() {
  return agentAuditResult?.undoAvailable === true
    && Array.isArray(agentAuditResult.nextUndoFiles)
    && agentAuditResult.nextUndoFiles.length
    ? agentAuditResult
    : null;
}

function invalidateAgentPreviewForSavedPaths(paths) {
  if (!agentPreviewResult || !paths.length) return;
  const saved = new Set(paths);
  if (!(agentPreviewResult.changes || []).some((change) => saved.has(change.path))) return;
  agentPreviewResult = null;
  agentAcceptedPaths.clear();
  agentReviewError = "A reviewed source changed. Load and review a fresh proposal preview.";
  renderAgentReview();
}

function updateAgentReviewActions() {
  const paths = (agentPreviewResult?.changes || []).map((change) => change.path).filter((path) => typeof path === "string");
  const dirtySources = [...documents.values()].some((entry) => entry.kind === "source" && entry.dirty);
  const allAccepted = paths.length > 0 && paths.every((path) => agentAcceptedPaths.has(path));
  $("#agent-open-proposal").disabled = actionBusy || !project;
  $("#agent-refresh-audit").disabled = actionBusy || !project || agentAuditLoading;
  $("#agent-undo").disabled = actionBusy || !project || !latestUndoAuditRecord();
  $("#agent-apply").disabled = actionBusy || !project || !agentPreviewResult?.valid || !allAccepted || dirtySources;
  $("#agent-preview-content").querySelectorAll("input[type='checkbox']").forEach((checkbox) => { checkbox.disabled = actionBusy; });
  if (!project) {
    setLabel($("#agent-accept-summary"), "Open a project before reviewing proposals.");
  } else if (dirtySources) {
    setLabel($("#agent-accept-summary"), "Save all changed source buffers, then load a fresh preview.");
  } else if (!paths.length) {
    setLabel($("#agent-accept-summary"), "Accept each changed source path to enable apply.");
  } else {
    const acceptedCount = paths.filter((path) => agentAcceptedPaths.has(path)).length;
    $("#agent-accept-summary").textContent = acceptedCount + " of " + paths.length + " changed source paths accepted";
  }
}

function renderAgentReview() {
  const status = $("#agent-status");
  status.dataset.kind = agentReviewError ? "error" : agentPreviewResult?.valid || agentReviewNotice ? "success" : "";
  if (agentReviewError) status.textContent = agentReviewError;
  else if (agentReviewNotice) status.textContent = agentReviewNotice;
  else if (agentAuditLoading && !agentPreviewResult) setLabel(status, "Loading local agent audit history…");
  else if (agentAuditError && !agentPreviewResult) status.textContent = "Audit unavailable: " + agentAuditError;
  else if (agentPreviewResult?.valid) {
    const targets = Array.isArray(agentPreviewResult.validatedTargets) ? agentPreviewResult.validatedTargets.join(", ") : "configured targets";
    status.textContent = "Validated " + (agentPreviewResult.proposalSchemaVersion || "agent proposal") + " for " + targets + ". Preview is write-free.";
  } else if (project) setLabel(status, "Load a saved UC agent proposal JSON file to review its changes.");
  else setLabel(status, "Open a project, then load a saved UC agent proposal JSON file.");

  const proposalPath = $("#agent-proposal-path");
  proposalPath.textContent = agentProposalPath || "";
  proposalPath.classList.toggle("hidden", !agentProposalPath);

  const previewHost = $("#agent-preview-content");
  previewHost.replaceChildren();
  if (!agentPreviewResult?.valid) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    setLabel(empty, "The validated proposal diff will appear here.");
    previewHost.append(empty);
  } else {
    const meta = document.createElement("div");
    meta.className = "agent-preview-meta";
    const changes = Array.isArray(agentPreviewResult.changes) ? agentPreviewResult.changes : [];
    meta.textContent = changes.length + " source file(s) · " + changes.reduce((count, change) => count + (change.edits?.length || 0), 0) + " edit(s) · no files written";
    previewHost.append(meta);
    for (const change of changes) {
      const card = document.createElement("section");
      card.className = "agent-change";
      const heading = document.createElement("label");
      heading.className = "agent-change-heading";
      const checkbox = document.createElement("input");
      checkbox.type = "checkbox";
      checkbox.checked = agentAcceptedPaths.has(change.path);
      checkbox.disabled = actionBusy;
      checkbox.addEventListener("change", () => {
        if (checkbox.checked) agentAcceptedPaths.add(change.path);
        else agentAcceptedPaths.delete(change.path);
        updateAgentReviewActions();
      });
      const path = document.createElement("span");
      path.textContent = change.path;
      heading.append(checkbox, path);
      card.append(heading);
      for (const edit of change.edits || []) {
        const row = document.createElement("div");
        row.className = "agent-edit";
        const location = document.createElement("span");
        location.className = "agent-edit-location";
        location.textContent = "Line " + (edit.line || 1) + ", column " + (edit.column || 1);
        const before = document.createElement("pre");
        before.className = "agent-edit-old";
        before.textContent = edit.oldText ?? "";
        const after = document.createElement("pre");
        after.className = "agent-edit-new";
        after.textContent = edit.newText ?? "";
        row.append(location, before, after);
        card.append(row);
      }
      previewHost.append(card);
    }
  }

  const auditHost = $("#agent-audit-content");
  const records = Array.isArray(agentAuditResult?.records) ? agentAuditResult.records : [];
  $("#agent-audit-count").textContent = String(agentAuditResult?.recordCount ?? records.length);
  auditHost.replaceChildren();
  if (agentAuditLoading && !agentAuditResult) {
    const loading = document.createElement("div");
    loading.className = "empty-state compact";
    setLabel(loading, "Loading audit history…");
    auditHost.append(loading);
  } else if (agentAuditError) {
    const error = document.createElement("div");
    error.className = "empty-state compact";
    error.textContent = agentAuditError;
    auditHost.append(error);
  } else if (!records.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    empty.textContent = project ? "No agent changes recorded for this project." : "Open a project to inspect its local audit.";
    auditHost.append(empty);
  } else {
    for (const record of [...records].slice(-8).reverse()) {
      const row = document.createElement("div");
      row.className = "agent-audit-row";
      const operation = document.createElement("span");
      operation.className = "agent-audit-operation";
      const timestamp = Number(record.timestampUnixMillis);
      const when = Number.isFinite(timestamp) && timestamp > 0 ? new Date(timestamp).toLocaleString() + " · " : "";
      operation.textContent = when + (record.operation || "unknown operation");
      const paths = document.createElement("span");
      paths.className = "agent-audit-paths";
      paths.textContent = (record.files || []).map((file) => file.path).filter(Boolean).join(", ") || "no source paths";
      row.append(operation, paths);
      auditHost.append(row);
    }
  }
  updateAgentReviewActions();
}

async function loadAgentProposal() {
  if (!project || actionBusy) return;
  const selected = await open({
    multiple: false,
    filters: [{ name: "UC agent proposal", extensions: ["json"] }],
  });
  if (typeof selected !== "string") return;
  cancelPendingAutoGeneration();
  if (!(await saveDirtyDocuments())) return;
  agentProposalPath = selected;
  agentPreviewResult = null;
  agentAcceptedPaths.clear();
  agentAuditError = null;
  agentReviewError = null;
  agentReviewNotice = null;
  renderAgentReview();
  setBusy(true, "Validating saved agent proposal…");
  try {
    const result = await invoke("agent_preview_proposal", { proposalPath: selected });
    if (result?.valid !== true || !Array.isArray(result.changes) || !result.changes.length) {
      throw new Error("UC returned no valid source changes for this proposal.");
    }
    agentPreviewResult = result;
    agentReviewError = null;
    appendLog("Agent proposal preview validated for " + result.changes.length + " source file(s).", { channel: "studio" });
  } catch (error) {
    agentPreviewResult = null;
    agentAcceptedPaths.clear();
    statusAgentError(error);
  } finally {
    setBusy(false);
    renderAgentReview();
  }
}

function statusAgentError(error) {
  const message = redactLogSecrets(String(error));
  agentReviewError = message;
  agentReviewNotice = null;
  $("#agent-status").textContent = message;
  $("#agent-status").dataset.kind = "error";
  appendLog("Agent review failed: " + message, { channel: "studio", severity: "error" });
}

async function applyAgentProposal() {
  if (!project || actionBusy || !agentPreviewResult?.valid || !agentProposalPath) return;
  const paths = agentPreviewResult.changes.map((change) => change.path);
  if (paths.some((path) => !agentAcceptedPaths.has(path))) return;
  if ([...documents.values()].some((entry) => entry.kind === "source" && entry.dirty)) {
    showToast("Save changed source buffers and load a fresh proposal preview before applying.", "warning");
    return;
  }
  const confirmed = window.confirm("Apply the reviewed proposal to these source files?\n\n" + paths.join("\n") + "\n\nUC will validate every configured target again before writing.");
  if (!confirmed) return;
  cancelPendingAutoGeneration();
  setBusy(true, "Applying agent proposal to " + paths.length + " source file(s)…");
  try {
    const report = await invoke("agent_apply_proposal", {
      proposalPath: agentProposalPath,
      expectedPreview: agentPreviewResult,
      acceptedPaths: paths,
    });
    liveDiagnostics = null;
    renderProject(report.project);
    await reloadAgentSourceBuffers(paths);
    agentPreviewResult = null;
    agentAcceptedPaths.clear();
    agentProposalPath = null;
    agentReviewError = null;
    agentReviewNotice = "Applied the reviewed proposal to " + paths.length + " source file(s).";
    appendLog("Applied agent proposal to " + paths.join(", ") + ".", { channel: "studio" });
    showToast("Agent proposal applied and recorded in the local audit.", "success");
  } catch (error) {
    statusAgentError(error);
  } finally {
    setBusy(false);
    renderAgentReview();
  }
  await refreshAgentAudit();
}

async function undoAgentProposal() {
  if (!project || actionBusy) return;
  const undoState = latestUndoAuditRecord();
  const paths = (undoState?.nextUndoFiles || []).filter((path) => typeof path === "string" && path);
  if (!record || !paths.length) return;
  if ([...documents.values()].some((entry) => entry.kind === "source" && entry.dirty)) {
    showToast("Save or close changed source buffers before undoing an agent proposal.", "warning");
    return;
  }
  if (!window.confirm("Undo the latest agent apply and restore these source files?\n\n" + paths.join("\n"))) return;
  cancelPendingAutoGeneration();
  setBusy(true, "Undoing the latest agent proposal…");
  try {
    const report = await invoke("agent_undo_last_apply", {
      expectedAudit: undoState,
      acceptedPaths: paths,
    });
    liveDiagnostics = null;
    renderProject(report.project);
    await reloadAgentSourceBuffers(paths);
    agentReviewError = null;
    agentReviewNotice = "Restored " + paths.length + " source file(s) from the latest agent apply.";
    appendLog("Undid agent apply for " + paths.join(", ") + ".", { channel: "studio" });
    showToast("The latest agent apply was undone.", "success");
  } catch (error) {
    statusAgentError(error);
  } finally {
    setBusy(false);
    renderAgentReview();
  }
  await refreshAgentAudit();
}

async function reloadAgentSourceBuffers(paths) {
  for (const path of paths) {
    const entry = documents.get("source:" + path);
    if (!entry || !project?.files.includes(path)) continue;
    entry.text = await invoke("read_source", { relativePath: path });
    entry.savedText = entry.text;
    entry.diskStatus = "";
    entry.dirty = false;
    entry.diagnostics = [];
  }
  renderFileTabs();
  if (activeKey && documents.has(activeKey)) activateDocument(activeKey);
  scheduleWorkspaceSessionSave();
  const active = documents.get(activeKey);
  if (active?.kind === "source") scheduleLiveValidation(active, 0);
}

async function refreshAgentAudit() {
  if (!project) {
    agentAuditResult = null;
    agentAuditError = null;
    renderAgentReview();
    return;
  }
  const workspaceRoot = project.root;
  agentAuditLoading = true;
  agentAuditError = null;
  renderAgentReview();
  try {
    const result = await invoke("agent_audit_history");
    if (project?.root !== workspaceRoot) return;
    agentAuditResult = result;
    agentAuditError = null;
  } catch (error) {
    if (project?.root !== workspaceRoot) return;
    agentAuditResult = null;
    agentAuditError = redactLogSecrets(String(error));
  } finally {
    if (project?.root === workspaceRoot) {
      agentAuditLoading = false;
      renderAgentReview();
    }
  }
}

function formatLogEntry(entry) {
  return `${new Date(entry.timestamp).toISOString()} [${entry.severity.toUpperCase()}] [${entry.channel}] ${entry.message}`;
}

async function copyVisibleLogs() {
  const contents = visibleLogEntries().map(formatLogEntry).join("\n");
  if (!contents) {
    showToast("There are no visible log entries to copy.", "info");
    return;
  }
  try {
    await navigator.clipboard.writeText(contents);
    showToast("Visible console entries copied.", "success");
  } catch {
    const temporary = document.createElement("textarea");
    temporary.value = contents;
    temporary.setAttribute("readonly", "");
    temporary.style.position = "fixed";
    temporary.style.opacity = "0";
    document.body.append(temporary);
    temporary.select();
    const copied = document.execCommand("copy");
    temporary.remove();
    showToast(copied ? "Visible console entries copied." : "Could not copy console entries.", copied ? "success" : "warning");
  }
}

function exportVisibleLogs() {
  const entries = visibleLogEntries();
  if (!entries.length) {
    showToast("There are no visible log entries to export.", "info");
    return;
  }
  const blob = new Blob([JSON.stringify(entries.map((entry) => ({
    timestamp: new Date(entry.timestamp).toISOString(),
    severity: entry.severity,
    channel: entry.channel,
    message: entry.message,
  })), null, 2)], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `uc-studio-logs-${new Date().toISOString().replaceAll(":", "-")}.json`;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  showToast("Visible console entries exported.", "success");
}

function absoluteSourcePath(relativePath) {
  if (!project) return relativePath;
  const separator = project.root.includes("\\") ? "\\" : "/";
  const rootPath = project.root.replace(/[\\/]+$/, "");
  const relative = relativePath.split(/[\\/]/).join(separator);
  return `${rootPath}${separator}${relative}`;
}

function relativeSourcePath(diagnostic) {
  if (diagnostic.source) return diagnostic.source;
  if (!project || !diagnostic.path) return "";
  const separator = project.root.includes("\\") ? "\\" : "/";
  const prefix = `${project.root.replace(/[\\/]+$/, "")}${separator}`;
  return diagnostic.path.startsWith(prefix)
    ? diagnostic.path.slice(prefix.length).replaceAll("\\", "/")
    : "";
}

let diagnosticsInvalidated = false;

function clearLiveDiagnostics() {
  diagnosticsInvalidated = true;
  liveDiagnostics = new Map();
  for (const docEntry of documents.values()) {
    if (docEntry.kind === "source") docEntry.diagnostics = [];
  }
  renderProblems();
}

function stepProblem(backwards) {
  if (!project || actionBusy) return;
  const active = documents.get(activeKey);
  let cursor;
  if (active?.kind === "source" && editorView) {
    const {doc, selection} = editorView.state;
    const head = selection.main.head;
    const line = doc.lineAt(head);
    cursor = {path:active.path, line:line.number, target:editorTarget,
      column:Array.from(doc.sliceString(line.from, head)).length + 1};
  }
  const item = adjacentProblem(currentProblems(), project.files, project.targets ?? [editorTarget],
    relativeSourcePath, cursor, backwards);
  if (!item) return showToast(diagnosticsInvalidated ? "Checking sources…" : "No source problems.", "info");
  void navigateToDiagnostic(item);
}

async function navigateToDiagnostic(diagnostic) {
  const sourcePath = relativeSourcePath(diagnostic);
  if (actionBusy || !sourcePath || !project?.files.includes(sourcePath)) return;
  const key = "source:" + sourcePath;
  if (activeKey !== key && !(await openSource(sourcePath))) return;
  if (activeKey !== key) return;
  if (diagnostic.target && project.targets?.includes(diagnostic.target) && editorTarget !== diagnostic.target) {
    switchEditorTarget(diagnostic.target);
    $("#workspace-target").value = editorTarget;
  }
  const state = editorView?.state;
  if (!state) return;
  const at = problemPosition(diagnostic);
  const lineNumber = Math.max(1, Math.min(at.line || 1, state.doc.lines));
  const line = state.doc.line(lineNumber);
  const position = offsetForColumn(line, at.column);
  editorView.dispatch({ selection: EditorSelection.cursor(position), scrollIntoView: true });
  editorView.focus();
}

function showGeneratedStatement(view) {
  const source = documents.get(activeKey);
  if (actionBusy || view !== editorView || source?.kind !== "source") return false;
  const head = view.state.selection.main.head;
  const row = view.state.doc.lineAt(head);
  const cursor = {target:editorTarget, line:row.number - 1, character:head - row.from};
  scheduleLiveValidation(source, 0, {view, head, cursor});
  validationTimer.flush();
  return true;
}

function scheduleLiveValidation(docEntry, delay = splitEnabled ? splitWait : 400, reveal = false, { navigation = false } = {}) {
  if (!project || docEntry?.kind !== "source") return;
  // Navigation still requests fresh hints. It should not blank an unchanged graph.
  if (dirtySource() && !(navigation && currentPreview(liveOutputs, previewState))) {
    previewState = "Updating preview…";
    refreshGraph();
    previewError = null;
    $("#preview-warning").hidden = true;
    sidePreview.pending();
    showPlanStatus();
    if (documents.get(activeKey)?.kind === "output") setLabel($("#dirty-indicator"), previewState);
  }
  if (autoGenerateEnabled && autoGenerationPending) {
    window.clearTimeout(autoGenerationTimer);
    autoGenerationTimer = null;
  }
  const request = ++validationSequence;
  const workspaceRoot = project.root;
  validationTimer.schedule({ docEntry, workspaceRoot, request, reveal }, delay, splitEnabled ? 420 : Infinity);
}

async function runLiveValidation({ docEntry, workspaceRoot, request, reveal }) {
  if (request !== validationSequence || project?.root !== workspaceRoot) return;
  const snapshot = project;
  const started = performance.now();
  let input;
  const isCurrent = () => request === validationSequence && project === snapshot &&
    project?.root === workspaceRoot && (!input || input.isCurrent());
  try {
    input = validationInput(documents, docEntry);
    const active = documents.get(activeKey);
    const hintPath = active?.kind === "source" ? active.path : null;
    const splitView = splitEnabled && active === docEntry && !actionBusy && !reveal ? editorView : null;
    const target = editorTarget;
    const result = await invoke("validate_source", { ...input.args, hintPath, cursor:reveal?.cursor ?? null,
      previewBase: input.args.preview ? previewBase(liveOutputs) : null });
    if (import.meta.env.UC_PREVIEW_FIXTURE) await window.holdPreviewReply?.(input.args);
    if (!isCurrent()) {
      // Validation runs serially. A newer edit can supersede this reply,
      // but a newer result cannot have overtaken it in the same workspace.
      if (splitView && splitEnabled && editorView === splitView && project === snapshot &&
          target === editorTarget && documents.get(activeKey) === docEntry && docEntry.dirty &&
          input.args.preview && !input.isCurrent() && !actionBusy && !windowClose.pending) {
        const frame = splitFrame(liveOutputs, project.outputs, result);
        if (frame) sidePreview.show(frame, target, "Updating…", currentSourceLocation());
      }
      return;
    }
    const { diagnostics } = result;
    if (input.args.preview) {
      const { files, pathsChanged, label, error } = previewResult(liveOutputs, result, input);
      previewError = error;
      previewState = label;
      liveOutputs = files;
      refreshOutputTabs();
      if (pathsChanged) renderTree();
    }
    diagnosticsInvalidated = false;
    const diagnosticsByPath = new Map();
    for (const diagnostic of diagnostics) {
      const sourcePath = relativeSourcePath(diagnostic);
      if (!sourcePath) continue;
      const absolutePath = absoluteSourcePath(sourcePath);
      const entries = diagnosticsByPath.get(absolutePath) || [];
      entries.push(diagnostic);
      diagnosticsByPath.set(absolutePath, entries);
    }
    liveDiagnostics = diagnosticsByPath;
    for (const openDocument of documents.values()) {
      if (openDocument.kind === "source") {
        openDocument.diagnostics = liveDiagnostics.get(absoluteSourcePath(openDocument.path)) || [];
      }
    }
    const activeDocument = documents.get(activeKey);
    if (activeDocument?.kind === "source" && editorView) {
      currentHints = activeDocument.path === hintPath ? result.hints ?? {} : {};
      currentSymbols = activeDocument.path === hintPath ? result.semantic_tokens ?? {} : {};
      editorView.dispatch({ effects: [setDiagnosticsEffect.of(activeDocument.diagnostics), typeHintEffect(),
        showSymbols.of(currentSymbols[editorTarget])] });
    }
    renderProblems();
    if (reveal?.cursor && !actionBusy && editorView === reveal.view && editorTarget === reveal.cursor.target &&
        editorView.state.selection.main.head === reveal.head && activeDocument === docEntry) {
      const hit = result.destination;
      const file = destinationFile(displayedOutputs(), editorTarget, hit);
      if (diagnostics.some(item => item.severity === "error")) {
        showToast("Resolve compiler errors before jumping to generated code.", "warning");
      } else if (!hit) {
        showToast("No generated statement at this cursor position for " + editorTarget + ".", "info");
      } else if (!file) {
        showToast("Output changed. Refresh the preview and try again.", "warning");
      } else if (!splitEnabled || !sidePreview.reveal(file.path, hit.line)) {
        openOutput(file);
        revealLine(editorView, hit.line);
      }
    }
    if (reveal && reveal === activeKey && !actionBusy) {
      document.querySelector(".dock-tab[data-panel='problems']").click();
      const file = preferredFile(targetFiles(displayedOutputs(), editorTarget), activeDocument?.path, currentSourceLocation());
      if (previewState || !file) {
        showToast(previewState || "No generated code is available for this target.", "warning");
      } else {
        if (activeDocument?.path !== file.path && (!splitEnabled || activeDocument?.kind !== "source")) openOutput(file);
        showToast("Live preview updated from unsaved sources.", "success");
      }
    }
    if (autoGenerateEnabled && autoGenerationPending) {
      if (diagnostics.some((diagnostic) => diagnostic.severity === "error")) {
        setAutoGenerateStatus("Auto Generate paused · resolve compiler errors");
      } else {
        const autoRequest = autoGenerationSequence;
        const remaining = Math.max(0, autoGenerationDeadline - Date.now());
        autoGenerationTimer = window.setTimeout(() => {
          autoGenerationTimer = null;
          void autoGenerateAfterValidation({ request: autoRequest, workspaceRoot, diagnostics });
        }, remaining);
      }
    }
    return { diagnostics, isCurrent };
  } catch (error) {
    if (isCurrent()) {
      previewState = "Preview unavailable · validation failed";
      refreshOutputTabs();
      if (reveal) showToast(previewState, "warning");
      appendLog(`Live validation failed for ${docEntry.path}: ${String(error)}`);
    }
  } finally {
    if (project === snapshot && input?.args.preview && splitEnabled) {
      splitWait = splitDelay(splitWait, performance.now() - started);
    }
  }
}

async function autoGenerateAfterValidation({ request, workspaceRoot, diagnostics }) {
  if (!autoGenerateEnabled || !autoGenerationPending || request !== autoGenerationSequence || project?.root !== workspaceRoot) return;
  if (recoveryNeedsReview()) {
    cancelPendingAutoGeneration();
    setAutoGenerateStatus("Auto Generate paused · save or discard restored edits first");
    return;
  }
  if (actionBusy || windowClose.pending || pendingWorkspaceDecision || $("#compare-dialog").open) {
    autoGenerationTimer = window.setTimeout(() => {
      autoGenerationTimer = null;
      void autoGenerateAfterValidation({ request, workspaceRoot, diagnostics });
    }, 250);
    return;
  }
  if (autoGenerationInFlight) return;
  if (diagnostics.some((diagnostic) => diagnostic.severity === "error")) {
    setAutoGenerateStatus("Auto Generate paused · resolve compiler errors");
    return;
  }

  window.clearTimeout(autoGenerationTimer);
  autoGenerationTimer = null;
  autoGenerationPending = false;
  autoGenerationDeadline = 0;
  autoGenerationSequence += 1;
  autoGenerationInFlight = true;
  let finalStatus = "Auto Generate stopped · review the Console";
  try {
    if (!(await saveDirtyDocuments())) {
      finalStatus = "Auto Generate paused · source changes could not be saved";
      return;
    }
    if (project?.root !== workspaceRoot) return;
    if (!project?.plan_valid) {
      finalStatus = "Auto Generate paused · resolve compiler errors";
      return;
    }
    if (hasOutputConflicts(project)) {
      finalStatus = "Auto Generate paused · resolve output conflicts";
      return;
    }
    if (hasObsoleteOutputs(project)) {
      finalStatus = "Auto Generate paused · review obsolete outputs";
      return;
    }

    setBusy(true, "Auto generating project files…");
    const report = await invoke("build_project");
    renderProject(report.project);
    if (report.success) {
      const { summary, log } = describeBuild(report);
      appendLog("Auto Generate · " + log, { channel: "generation", severity: "info" });
      finalStatus = "Auto Generate · " + summary;
    } else {
      const outputText = [report.stdout, report.stderr].filter(Boolean).join("\n");
      appendLog(outputText || `Auto Generate stopped with exit code ${report.exit_code}.`, { channel: "generation", severity: "error" });
      finalStatus = "Auto Generate stopped · review the Console";
    }
  } catch (error) {
    appendLog(`Auto Generate failed: ${String(error)}`, { channel: "generation", severity: "error" });
    finalStatus = "Auto Generate stopped · review the Console";
  } finally {
    autoGenerationInFlight = false;
    if (actionBusy) setBusy(false, finalStatus);
    else setAutoGenerateStatus(finalStatus);
  }
}

function renderProject(snapshot, initialGeneration) {
  if (project?.root === snapshot.root) {
    for (const entry of documents.values()) {
      if (entry.kind === "source" && project.sources.includes(entry.path) && !snapshot.sources.includes(entry.path)) {
        formerSources.add(entry);
      }
    }
  }
  if (project?.root !== snapshot.root) {
    chat.clear();
    splitWait = splitDelay(0, 0);
    gitStatusSnapshot = null;
    gitStatusError = null;
    gitStatusLoading = false;
    gitBranchesSnapshot = null;
    gitBranchesError = null;
    gitBranchesLoading = false;
    gitTagsSnapshot = null;
    gitTagsError = null;
    gitTagsLoading = false;
    gitStashesSnapshot = null;
    gitStashesError = null;
    gitStashesLoading = false;
    pendingGitStashDrop = null;
    pendingGitBranchDelete = null;
    sourceHistoryController?.reset();
    $("#git-branches-dialog").close();
    $("#git-branch-delete-dialog").close();
    $("#git-tags-dialog").close();
    $("#git-stashes-dialog").close();
    $("#git-stash-drop-dialog").close();
    $("#source-history-dialog").close();
    gitCommitReview = null;
    $("#git-commit-dialog").close();
    agentProposalPath = null;
    agentPreviewResult = null;
    agentAcceptedPaths.clear();
    agentReviewError = null;
    agentReviewNotice = null;
    agentAuditResult = null;
    agentAuditError = null;
    agentAuditLoading = false;
  }
  loadAutoGeneratePreferences(snapshot.root, initialGeneration);
  project = snapshot;
  liveOutputs = null;
  previewState = "";
  previewError = null;
  $("#project-name").textContent = snapshot.name;
  $("#project-root").textContent = snapshot.root;
  const projectTargets = Array.isArray(snapshot.targets) && snapshot.targets.length ? snapshot.targets : [snapshot.target];
  if (editorTargetRoot !== snapshot.root || !projectTargets.includes(editorTarget)) {
    editorTarget = snapshot.target;
    editorTargetRoot = snapshot.root;
  }
  const targetPicker = $("#workspace-target");
  targetPicker.replaceChildren(...projectTargets.map((target) => {
    const option = document.createElement("option");
    option.value = target;
    option.textContent = target[0].toUpperCase() + target.slice(1);
    return option;
  }));
  targetPicker.value = editorTarget;
  refreshOutputTabs({ rebuildingPlan: true });
  const pendingSource = dirtySource();
  if (pendingSource) scheduleLiveValidation(pendingSource);
  targetPicker.disabled = projectTargets.length < 2;
  showEditorTarget();
  $("#file-count").textContent = String(snapshot.files.length + snapshot.outputs.length);
  $(".target-tab").textContent = editorTarget[0].toUpperCase() + editorTarget.slice(1);
  $(".target-tab").disabled = snapshot.outputs.length === 0;
  renderTree();
  renderPlan();
  renderProblems();
  renderGitStatus();
  if (snapshot.logs) appendLog(snapshot.logs);
  updateActions();
  renderAgentReview();
}

function outputRole(path) {
  return String(path || "").replaceAll("\\", "/").split("/").at(-1).replace(/\.(?:py|js|cjs|rs)$/i, "");
}

function switchEditorTarget(target) {
  const projectTargets = Array.isArray(project?.targets) && project.targets.length ? project.targets : [project?.target];
  if (!project || !projectTargets.includes(target)) return;
  editorTarget = target;
  refreshGraph();
  if (documents.get(activeKey)?.kind === "source") editorView?.dispatch({
    effects: [typeHintEffect(), showSymbols.of(currentSymbols[editorTarget])],
  });
  renderSidePreview();
  dismissSignature(editorView);
  showEditorTarget();
  $(".target-tab").textContent = editorTarget[0].toUpperCase() + editorTarget.slice(1);
  clearReferenceResults();
  const active = documents.get(activeKey);
  if (active?.kind === "output") {
    const outputs = displayedOutputs();
    const activeOutput = outputs.find((output) => output.path === active.path);
    const preferredRole = outputRole(activeOutput?.path);
    const matchingOutput = outputs.find((output) => output.target === target && outputRole(output.path) === preferredRole)
      || outputs.find((output) => output.target === target);
    if (matchingOutput) openOutput(matchingOutput);
    else {
      returnToSource();
      showToast(`No generated preview is available for ${target} yet.`, "info");
    }
  }
}

function renderTree() {
  tree.replaceChildren();
  if (!project) {
    tree.innerHTML = '<div class="empty-state">Choose a UC project folder to see its source and generated files.</div>';
    bindTemplate(tree);
    return;
  }
  const sourceHeading = document.createElement("div");
  sourceHeading.className = "tree-section";
  setLabel(sourceHeading, "UC SOURCE");
  tree.append(sourceHeading);
  appendPathTree(tree, project.files, "source", (path) => {
    const item = document.createElement("button");
    item.className = "tree-item source-item";
    item.type = "button";
    item.title = path;
    if (activeKey === `source:${path}`) {
      item.classList.add("selected");
      item.setAttribute("aria-current", "page");
    }
    const icon = document.createElement("span");
    icon.className = "file-icon uc-icon";
    setLabel(icon, "U");
    const label = document.createElement("span");
    label.className = "tree-label";
    label.textContent = path.replaceAll("\\", "/").split("/").at(-1);
    item.append(icon, label);
    if (project.excluded.includes(path)) {
      const badge = document.createElement("span");
      badge.className = "excluded-badge";
      badge.textContent = "excluded";
      item.append(badge);
    }
    item.addEventListener("click", () => openSource(path));
    return item;
  });
  const outputHeading = document.createElement("div");
  outputHeading.className = "tree-section output-section-heading";
  setLabel(outputHeading, "GENERATED PREVIEW");
  tree.append(outputHeading);
  const outputsByPath = new Map(displayedOutputs().map((output) => [output.path, output]));
  appendPathTree(tree, [...outputsByPath.keys()], "output", (path) => {
    const output = outputsByPath.get(path);
    if (!output) return document.createDocumentFragment();
    const item = document.createElement("button");
    item.className = "tree-item output-item";
    item.type = "button";
    item.title = output.path;
    if (activeKey === `output:${output.path}`) {
      item.classList.add("selected");
      item.setAttribute("aria-current", "page");
    }
    const icon = document.createElement("span");
    icon.className = "file-icon native-icon";
    icon.textContent = targetGlyph(output.target || project.target);
    const label = document.createElement("span");
    label.className = "tree-label";
    label.textContent = output.path.replaceAll("\\", "/").split("/").at(-1);
    const status = document.createElement("span");
    status.className = `output-status ${output.status}`;
    status.title = output.conflict || output.status;
    status.textContent = output.status;
    item.append(icon, label, status);
    item.addEventListener("click", () => openOutput(output));
    return item;
  });
}

function appendPathTree(host, paths, section, createFileItem) {
  const rootNode = { directories: new Map(), files: [] };
  let nextFolderId = 0;
  for (const rawPath of paths) {
    if (typeof rawPath !== "string" || !rawPath) continue;
    const segments = rawPath.replaceAll("\\", "/").split("/").filter(Boolean);
    if (!segments.length) continue;
    let node = rootNode;
    for (const segment of segments.slice(0, -1)) {
      if (!node.directories.has(segment)) {
        node.directories.set(segment, { directories: new Map(), files: [] });
      }
      node = node.directories.get(segment);
    }
    node.files.push({ name: segments.at(-1), path: rawPath });
  }

  const appendNode = (parent, node, parentPath) => {
    for (const [name, child] of [...node.directories].sort(([left], [right]) => left.localeCompare(right))) {
      const path = parentPath ? `${parentPath}/${name}` : name;
      const key = `${section}:${path}`;
      const isCollapsed = collapsedTreeFolders.has(key);
      const folder = document.createElement("button");
      folder.className = "tree-item tree-folder";
      folder.type = "button";
      folder.setAttribute("aria-expanded", String(!isCollapsed));
      folder.setAttribute("aria-label", `${isCollapsed ? "Expand" : "Collapse"} ${name} folder`);
      folder.title = path;
      const chevron = document.createElement("span");
      chevron.className = "folder-chevron";
      chevron.setAttribute("aria-hidden", "true");
      chevron.textContent = isCollapsed ? "›" : "⌄";
      const icon = document.createElement("span");
      icon.className = "folder-icon";
      icon.setAttribute("aria-hidden", "true");
      icon.textContent = "▰";
      const label = document.createElement("span");
      label.className = "tree-label";
      label.textContent = name;
      folder.append(chevron, icon, label);
      parent.append(folder);

      const children = document.createElement("div");
      children.className = "tree-folder-children";
      children.id = `${section}-tree-folder-${++nextFolderId}`;
      children.hidden = isCollapsed;
      folder.setAttribute("aria-controls", children.id);
      folder.addEventListener("click", () => {
        if (collapsedTreeFolders.has(key)) collapsedTreeFolders.delete(key);
        else collapsedTreeFolders.add(key);
        const collapsed = collapsedTreeFolders.has(key);
        folder.setAttribute("aria-expanded", String(!collapsed));
        folder.setAttribute("aria-label", `${collapsed ? "Expand" : "Collapse"} ${name} folder`);
        chevron.textContent = collapsed ? "›" : "⌄";
        children.hidden = collapsed;
      });
      parent.append(children);
      appendNode(children, child, path);
    }
    for (const file of node.files.sort((left, right) => left.name.localeCompare(right.name))) {
      parent.append(createFileItem(file.path));
    }
  };

  appendNode(host, rootNode, "");
}

function targetGlyph(target) {
  return target === "python" ? "Py" : target === "javascript" ? "JS" : "Rs";
}

function hasOutputConflicts(snapshot) {
  return Boolean(snapshot?.outputs?.some((output) => output.status === "conflict")
    || snapshot?.obsolete?.some((output) => output.status === "conflict" || typeof output.conflict === "string"));
}

function hasObsoleteOutputs(snapshot) {
  return Boolean(snapshot?.obsolete?.some((output) => output.status === "obsolete"));
}

async function openComparison(outputPath) {
  const view = editorView;
  const entry = documents.get(activeKey);
  const snapshot = project;
  try {
    const { compare, restoreChunk } = await import("./compare.js");
    if (!project || project !== snapshot || actionBusy || document.querySelector("dialog[open]")) return;
    const dialog = $("#compare-dialog");
    if (outputPath) {
      if (previewState) return showToast(previewState, "warning");
      const saved = project.outputs.find(file => file.path === outputPath);
      const live = liveOutputs?.find(file => file.path === outputPath);
      if (!liveOutputs || (!saved && !live)) return;
      compare(dialog, { path: outputPath, before: saved?.contents ?? "", after: live?.contents ?? "",
        target: previewTarget(live ?? saved, editorTarget) });
    } else if (view && view === editorView && entry?.kind === "source" && !view.state.readOnly) {
      const original = view.state.doc;
      const before = entry.savedText;
      compare(dialog, { path: entry.path, before, after: original,
        restore: (saved, chunk) => editorView === view && !actionBusy && entry.savedText === before &&
          restoreChunk(view, original, saved, chunk) });
    }
  } catch (error) {
    showToast(String(error), "error");
  }
}

function showPlanStatus() {
  const label = $("#live-plan-status");
  if (!label) return;
  label.hidden = !previewState && !liveOutputs;
  setLabel(label, previewState || "Unsaved changes");
}

function refreshLivePlan() {
  const list = $("#live-plan-changes");
  if (!list) return;
  showPlanStatus();
  const changes = livePlanChanges(project.outputs, liveOutputs);
  const key = liveOutputs ? JSON.stringify(changes) : "";
  if (list.dataset.key === key) return;
  list.dataset.key = key;
  list.replaceChildren();
  const absent = new Set();
  for (const item of changes) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = "plan-card";
    const path = document.createElement("span");
    path.className = "plan-path";
    path.textContent = path.title = item.path;
    const status = document.createElement("span");
    status.className = "plan-status";
    status.textContent = item.status;
    card.append(path, status);
    if (item.status === "absent") {
      absent.add(item.path);
      card.disabled = true;
      card.title = "Missing from the live preview. No file has been deleted.";
    } else card.onclick = () => openOutput(item);
    const row = document.createElement("div");
    row.className = "live-plan-row";
    const diff = document.createElement("button");
    diff.className = "git-diff-button";
    diff.type = "button";
    diff.textContent = "Diff";
    diff.setAttribute("aria-label", "Compare generated output " + item.path);
    diff.onclick = () => openComparison(item.path);
    row.append(card, diff);
    list.append(row);
  }
  if (liveOutputs && !changes.length) setLabel(list, "Generated code matches the saved plan.");
  for (const card of document.querySelectorAll("#generation-plan button[data-output]")) {
    card.disabled = absent.has(card.dataset.output);
  }
}

function reverseReady(workspace) {
  return project?.root === workspace && !actionBusy && !dirtySource() &&
    !recoveryPendingSnapshot && !autoGenerationInFlight;
}

async function reviewNative(native, action = "apply") {
  const switching = action === "framework";
  const updating = switching && native === project.framework;
  const undo = action === "undo";
  const finish = action === "finish";
  const workspace = project.root;
  if (!reverseReady(workspace)) return;
  cancelPendingAutoGeneration();
  setBusy(true, switching ? "Checking framework compatibility…" : "Checking generated file…");
  const dialog = $("#reverse-dialog");
  const host = $("#reverse-changes");
  const apply = $("#reverse-apply");
  const status = $("#reverse-status");
  const count = $("#reverse-count");
  host.replaceChildren();
  dialog.querySelector(".eyebrow").textContent = switching ? "FRAMEWORK" : "REVERSE IMPORT";
  $("#reverse-title").textContent = updating ? "Review route adapter update" : switching ? "Review framework switch" : finish ? "Review generated output" : undo ? "Review undo" : "Review UC changes";
  apply.textContent = updating ? "Update app.py" : switching ? "Switch framework" : finish ? "Finish import" : undo ? "Undo import" : "Apply to UC";
  $("#reverse-native").textContent = updating ? native + " · app.py" : switching ? project.framework + " → " + native : native;
  apply.disabled = true;
  apply.onclick = null;
  count.textContent = "";
  dialog.onclose = () => {
    // A close event from the previous review can arrive after reopening.
    if (dialog.open) return;
    host.replaceChildren();
    apply.onclick = null;
  };
  try {
    const preview = finish ? "preview-finish" : undo ? "preview-undo" : "preview";
    const review = switching
      ? await invoke("framework_project", { workspace, destination:native, paths:[] })
      : await invoke("reverse_project", { workspace, native, action:preview, paths:[] });
    if (project?.root !== workspace || windowClose.pending) return;
    if (undo || finish) $("#reverse-native").textContent = review.native;
    const changes = (switching ? review.review.changes : review.changes) ?? [];
    if (switching && !review.canSwitch) {
      status.textContent = review.blockers.join("\n");
    } else if ((!switching && !review.proposal_available) || !changes.length) {
      const locations = (review.conflicts ?? []).map(c => c.path + ":" + c.source_line + " · " + c.function);
      status.textContent = [review.reason || (review.already_present ? "Already imported." : "No native edits found."), ...locations].join("\n");
    } else {
      status.textContent = updating ? review.notes.join("\n") : switching
        ? [...review.notes, "Compare and accept each file. UC code and installed packages stay unchanged. Install the new dependencies separately."].join("\n")
        : finish
        ? (review.output_changed ? "Replace this output with the compared version generated from UC." : "Output text already matches UC. The file will stay untouched.") +
          " This refreshes " + review.refresh_manifest + " and ends the option to undo this import. UC files stay unchanged."
        : undo
        ? "Compare each file and accept all restorations to return to the UC sources saved before import. The generated file stays untouched."
        : "Compare each file and select the changes to accept. The generated file stays untouched.";
      const accepted = new Set();
      const paths = changes.map(change => change.path);
      const update = () => {
        count.textContent = accepted.size + " of " + paths.length + (paths.length === 1 ? " file accepted" : " files accepted");
        apply.disabled = accepted.size !== paths.length;
      };
      for (const change of changes) {
        const row = document.createElement("div");
        row.className = "agent-change";
        const label = document.createElement("label");
        const box = document.createElement("input");
        box.type = "checkbox";
        box.disabled = true;
        box.onchange = () => {
          if (box.checked) accepted.add(change.path);
          else accepted.delete(change.path);
          update();
        };
        label.append(box, " ", change.path);
        const diff = document.createElement("button");
        diff.type = "button";
        diff.className = "button button-secondary";
        setLabel(diff, "Compare");
        diff.onclick = async () => {
          try {
            const { compare } = await import("./compare.js");
            if (!dialog.open || !row.isConnected) return;
            compare($("#compare-dialog"), { ...change, framework:switching, reverse:!finish && !switching,
              target:switching ? "python" : review.target, undo, finish });
            box.disabled = false;
          } catch (error) { status.textContent = String(error); }
        };
        row.append(label, diff);
        host.append(row);
      }
      update();
      apply.onclick = () => {
        if (accepted.size !== paths.length) return;
        if (!reverseReady(workspace)) {
          setLabel(status, "The workspace is busy or has unsaved changes. Close this review, save and try again.");
          return;
        }
        dialog.close();
        if (switching) void switchFramework({ workspace, destination:native, paths, review });
        else void writeReverse({ workspace, native:review.native, paths, action }, review);
      };
    }
  } catch (error) { status.textContent = String(error); }
  finally { setBusy(false); }
  if (project?.root === workspace && !windowClose.pending) dialog.showModal();
}

async function switchFramework(request) {
  if (!reverseReady(request.workspace)) return;
  const updating = request.destination === project.framework;
  setBusy(true, updating ? "Updating route adapter…" : "Switching framework…");
  cancelPendingAutoGeneration();
  try {
    const report = await invoke("framework_project", request);
    if (report.result.backupWarnings?.length) appendLog(JSON.stringify(report.result.backupWarnings), {severity:"warning"});
    if (report.refreshError) throw new Error("Framework changed. Reopen this project. " + report.refreshError);
    renderProject(report.project);
    const message = updating ? "Updated app.py. Generate, run your HTTP tests and restart the local server."
      : "Switched to " + request.destination + ". Follow README.md to install dependencies and run the HTTP tests.";
    appendLog(message);
    showToast(message, "success");
  } catch (error) {
    appendLog(String(error), {severity:"error"});
    showToast(String(error), "error");
  } finally { setBusy(false); }
}

async function writeReverse(request, review) {
  if (!reverseReady(request.workspace)) return;
  const undo = request.action === "undo";
  const finish = request.action === "finish";
  cancelPendingAutoGeneration();
  setBusy(true, finish ? "Finishing import…" : undo ? "Restoring UC files…" : "Applying reviewed UC changes…");
  let written = false;
  try {
    const report = await invoke("reverse_project", { ...request, review });
    written = true;
    if (!finish) invalidateAgentPreviewForSavedPaths(request.paths);
    liveDiagnostics = null;
    if (report.project) renderProject(report.project);
    else renderPlan();
    if (!finish) await reloadAgentSourceBuffers(request.paths);
    if (report.refreshError) throw new Error(report.refreshError);
    if (report.result.backup_warnings?.length) appendLog(JSON.stringify(report.result.backup_warnings), {severity:"warning"});
    showToast(finish ? "Import finished. Output matches UC." : undo ? "Import undone." : "UC changes applied. Review finish or undo before editing.", "success");
  } catch (error) {
    const message = (written ? "Files changed on disk. Reopen the project to refresh. " : "") + String(error);
    appendLog(message, { severity:"error" });
    showToast(message, "error");
  } finally { setBusy(false); }
}

function openProjectExport(action) {
  const openapi = action === "openapi";
  const models = action === "typescript-models";
  const sqlite = action === "sqlite-schema";
  const adapter = action === "sqlite-python";
  const workspace = project?.root;
  if (!workspace || !reverseReady(workspace)) return;
  const dialog = $("#client-dialog");
  const field = $("#client-path");
  const status = $("#client-status");
  const code = $("#client-code");
  const create = $("#client-create");
  const compareButton = $("#client-compare");
  const close = $("#client-close");
  const check = $("#client-check");
  const label = models ? "TypeScript model declarations" : adapter ? "SQLite Python adapter" : sqlite ? "SQLite schema" : openapi ? "OpenAPI document" : "TypeScript API client";
  $("#client-title").textContent = label;
  close.setAttribute("aria-label", "Close " + label + " preview");
  code.setAttribute("aria-label", label + " generated from saved UC files");
  let review = null;
  let writing = false;
  const reset = message => {
    review = null;
    status.textContent = message;
    code.textContent = "";
    create.disabled = true;
    compareButton.hidden = true;
  };
  const run = async save => {
    const path = field.value;
    if (actionBusy || !dialog.open) return;
    if (!reverseReady(workspace)) return reset("Save your UC changes and reopen this preview.");
    if (save && (review?.status !== "new" || review.path !== path)) return;
    const reviewed = save ? review.text : null;
    cancelPendingAutoGeneration();
    writing = save;
    field.disabled = check.disabled = create.disabled = true;
    close.disabled = save;
    compareButton.hidden = true;
    setBusy(true, save ? "Creating " + label + "…" : "Checking saved UC files…");
    if (!save) reset("Checking saved UC files…");
    else status.textContent = "Creating " + path + "…";
    try {
      const result = await invoke("export_project_file", { workspace, path, reviewed, action });
      if (!dialog.open || project?.root !== workspace || windowClose.pending) return;
      if (save) {
        dialog.close();
        appendLog("Created " + label + " " + path, {channel:"build"});
        showToast("Created " + path, "success");
        return;
      }
      review = { ...result, path };
      status.textContent = result.status === "new"
        ? (models ? "Review all saved models, including those outside API routes. Int fields use decimal strings." : adapter ? "New Python file · Review alongside schema.sql before importing." : sqlite ? "New SQL file · Review all model tables. No database will be opened." : openapi ? "New file · Review the UC routes and /// comments before sharing." : "New file · Review the client generated from saved UC routes.")
        : result.status === "current" ? path + (models || sqlite || adapter ? " matches the saved UC models." : " matches the saved UC routes.")
        : path + " differs. Compare the files or preview a new filename to keep both.";
      code.textContent = result.text;
      code.scrollTop = models || openapi || sqlite || adapter ? 0 : code.scrollHeight;
      compareButton.hidden = result.status !== "different";
      create.disabled = result.status !== "new";
    } catch (error) {
      reset(String(error));
    } finally {
      writing = false;
      field.disabled = check.disabled = close.disabled = false;
      setBusy(false);
    }
  };
  field.value = models ? "models.d.ts" : adapter ? "uc_db.py" : sqlite ? "schema.sql" : openapi ? "openapi.json" : "client.ts";
  field.oninput = () => reset("Preview the new filename before creating a file.");
  $("#client-form").onsubmit = event => { event.preventDefault(); void run(false); };
  create.onclick = () => void run(true);
  close.onclick = () => dialog.close();
  dialog.oncancel = event => { if (writing) event.preventDefault(); };
  dialog.onclose = () => { if (!dialog.open) reset(""); };
  compareButton.onclick = async () => {
    const snapshot = review;
    if (snapshot?.status !== "different") return;
    try {
      const { compare } = await import("./compare.js");
      if (!dialog.open || review !== snapshot) return;
      compare($("#compare-dialog"), { path:snapshot.path, before:snapshot.before,
        after:snapshot.text, finish:true, target:adapter ? "python" : sqlite ? "sql" : "javascript" });
    } catch (error) { status.textContent = String(error); }
  };
  dialog.showModal();
  void run(false);
}

function openLinters() {
  const workspace = project?.root;
  if (!workspace || actionBusy) return;
  linterDialog(async (manifest, run) => {
    if (run && dirtySource()) throw Error("Save all source changes before checking the project.");
    if (actionBusy || workspace !== project?.root) throw Error("Reopen extensions when the project is ready.");
    const result = await invoke("lint_plugin", { workspace, manifest, run });
    if (workspace !== project?.root || windowClose.pending) throw Error("Workspace changed.");
    return result;
  }, item => workspace === project?.root && navigateToDiagnostic(item));
}

function reverseButton(host, mode, text, run) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "button button-secondary";
  button.dataset.reverse = mode;
  button.textContent = uiText(text);
  button.onclick = run;
  host.append(button);
}

function renderPlan() {
  const host = $("#generation-plan");
  host.replaceChildren();
  if (!project) {
    setLabel($("#plan-state"), "No project");
    $("#plan-state").className = "state-pill";
    host.innerHTML = '<div class="empty-state">Generated output paths, contents, and ownership conflicts appear here before writing.</div>';
    bindTemplate(host);
    return;
  }
  const obsolete = Array.isArray(project.obsolete) ? project.obsolete : [];
  const conflicts = project.outputs.filter((output) => output.status === "conflict").length
    + obsolete.filter((output) => output.status === "conflict" || typeof output.conflict === "string").length;
  const stale = project.outputs.filter((output) => output.status === "stale");
  const pill = $("#plan-state");
  pill.textContent = conflicts && document.documentElement.lang === "de" ? conflicts + (conflicts === 1 ? " Konflikt" : " Konflikte") : conflicts ? `${conflicts} conflict${conflicts === 1 ? "" : "s"}` : uiText(!project.plan_valid ? "Fix diagnostics" : stale.length ? "Needs update" : "Write-free");
  pill.className = `state-pill ${conflicts ? "conflict-pill" : !project.plan_valid ? "invalid-pill" : stale.length ? "stale-pill" : "clean-pill"}`;
  const label = document.createElement("div");
  label.id = "live-plan-status";
  label.className = "plan-note";
  const changes = document.createElement("div");
  changes.id = "live-plan-changes";
  const saved = document.createElement("div");
  saved.className = "plan-note";
  saved.setAttribute("role", "status");
  saved.textContent = project.diskNotice || uiText("Saved plan · conflicts checked on disk");
  host.append(label, changes, saved);
  if (project.framework) {
    const next = project.framework === "flask" ? "fastapi" : "flask";
    reverseButton(host, "framework", next === "fastapi" ? "Switch to FastAPI…" : "Switch to Flask…",
      () => reviewNative(next, "framework"));
    reverseButton(host, "adapter", "Update route adapter…", () => reviewNative(project.framework, "framework"));
    reverseButton(host, "client", "TypeScript API client…", () => openProjectExport("api-client"));
    reverseButton(host, "openapi", "OpenAPI documentation…", () => openProjectExport("openapi"));
  }
  reverseButton(host, "lint", "Linter extensions…", openLinters);
  reverseButton(host, "models", "TypeScript models…", () => openProjectExport("typescript-models"));
  reverseButton(host, "sqlite-python", "SQLite Python adapter…", () => openProjectExport("sqlite-python"));
  reverseButton(host, "sqlite", "SQLite schema…", () => openProjectExport("sqlite-schema"));
  const reversible = project.source_root && project.split === "single";
  if (reversible) {
    reverseButton(host, "baseline", "Generate with snapshot…", () => {
      if (window.confirm("Generate files and keep a plaintext copy of all included UC sources in the project folder? Each distinct version creates a private .ucbaseline file. Keep it through undo.")) void generateFiles(true);
    });
    if (project.reverse_checkpoint) {
      reverseButton(host, "finish", "Review finish…", () => reviewNative("", "finish"));
      reverseButton(host, "undo", "Review undo…", () => reviewNative("", "undo"));
    }
  }
  for (const output of project.outputs) {
    const card = document.createElement("button");
    card.dataset.output = output.path;
    card.type = "button";
    card.className = "plan-card";
    const heading = document.createElement("span");
    heading.className = "plan-path";
    heading.textContent = output.path;
    const status = document.createElement("span");
    status.className = `plan-status ${output.status}`;
    status.textContent = output.status;
    card.append(heading, status);
    if (output.symbol) {
      const owner = document.createElement("span");
      owner.className = "plan-owner";
      owner.textContent = output.symbol;
      card.append(owner);
    }
    if (output.conflict) {
      const conflict = document.createElement("span");
      conflict.className = "plan-conflict";
      conflict.textContent = output.conflict;
      card.append(conflict);
    }
    card.addEventListener("click", () => openOutput(output));
    host.append(card);
    if (reversible) reverseButton(host, "preview", "Review edits · " + output.path, () => reviewNative(output.path));
  }
  for (const output of obsolete) {
    const card = document.createElement("div");
    card.className = "plan-card obsolete-card";
    const heading = document.createElement("span");
    heading.className = "plan-path";
    heading.textContent = output.path || "Obsolete output";
    const status = document.createElement("span");
    status.className = `plan-status ${output.status || "obsolete"}`;
    status.textContent = output.status === "obsolete" ? "will remove" : output.status || "obsolete";
    card.append(heading, status);
    if (output.target) {
      const owner = document.createElement("span");
      owner.className = "plan-owner";
      owner.textContent = output.target;
      card.append(owner);
    }
    if (output.conflict) {
      const conflict = document.createElement("span");
      conflict.className = "plan-conflict";
      conflict.textContent = output.conflict;
      card.append(conflict);
    }
    host.append(card);
  }
  if (!project.outputs.length && !obsolete.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    empty.textContent = uiText(project.plan_valid ? "No generated files were planned." : "Saved sources have compiler errors.");
    host.append(empty);
  }
  const note = document.createElement("div");
  note.className = "plan-note";
  setLabel(note, "Preview does not write files or execute project code.");
  host.append(note);
  refreshLivePlan();
}

function currentProblems() {
  return projectProblems(project, liveDiagnostics, absoluteSourcePath);
}

function renderProblems() {
  const host = $("#problems-panel");
  host.replaceChildren();
  const diagnostics = currentProblems();
  $("#problem-count").textContent = String(diagnostics.length);
  if (!diagnostics.length) {
    const empty = document.createElement("div");
    empty.className = "empty-state compact";
    empty.textContent = project ? "No compiler diagnostics in the last project preview." : "Diagnostics from the UC project compiler will appear here.";
    host.append(empty);
    return;
  }
  for (const diagnostic of diagnostics) {
    const row = document.createElement("div");
    row.className = `problem-row ${diagnostic.severity || "error"}`;
    row.setAttribute("role", "button");
    row.setAttribute("tabindex", "0");
    const severity = document.createElement("span");
    severity.className = "problem-severity";
    severity.textContent = diagnostic.severity === "warning" ? "△" : "!";
    const body = document.createElement("div");
    body.className = "problem-body";
    const message = document.createElement("div");
    message.className = "problem-message";
    message.textContent = diagnostic.message || diagnostic.diagnostic?.message || "Compiler diagnostic";
    const location = document.createElement("div");
    location.className = "problem-location";
    const path = diagnostic.source || diagnostic.path || "";
    const line = diagnostic.line || diagnostic.span?.start?.line || diagnostic.diagnostic?.span?.start?.line;
    location.textContent = [path, line ? `line ${line}` : "", diagnostic.target || "", diagnostic.code || diagnostic.diagnostic?.code || ""].filter(Boolean).join(" · ");
    body.append(message, location);
    row.append(severity, body);
    row.addEventListener("click", () => navigateToDiagnostic(diagnostic));
    row.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      navigateToDiagnostic(diagnostic);
    });
    host.append(row);
  }
}

function renderFileTabs() {
  fileTabs.replaceChildren();
  let tabIndex = 0;
  for (const [key, docEntry] of documents) {
    closedTabs.forget(key);
    const tab = document.createElement("button");
    tab.type = "button";
    tab.disabled = actionBusy;
    tab.id = `open-file-tab-${tabIndex}`;
    tab.className = `file-tab${key === activeKey ? " active" : ""}`;
    tab.setAttribute("role", "tab");
    tab.setAttribute("aria-selected", key === activeKey ? "true" : "false");
    tab.setAttribute("aria-controls", "editor-host");
    tab.tabIndex = key === activeKey ? 0 : -1;
    tab.setAttribute("aria-label", `${docEntry.path}${docEntry.dirty ? ", unsaved changes" : ""}. Press Delete to close this tab.`);
    tab.setAttribute("aria-keyshortcuts", "Delete");
    tab.title = docEntry.path;
    const marker = docEntry.kind === "source" ? "uc" : "native";
    const icon = document.createElement("span");
    icon.className = `file-icon ${marker}-icon`;
    icon.textContent = docEntry.kind === "source" ? "U" : targetGlyph(docEntry.target || project?.target || "python");
    const label = document.createElement("span");
    label.textContent = docEntry.path.split(/[\\/]/).at(-1);
    tab.append(icon, label);
    if (docEntry.diskStatus) {
      const notice = docEntry.diskStatus === "changed" ? "Changed on disk" : "File unavailable";
      tab.title += " · " + notice;
      tab.setAttribute("aria-label", notice + ". " + tab.getAttribute("aria-label"));
      const marker = document.createElement("span");
      marker.className = "disk-tab-marker";
      marker.textContent = "!";
      tab.append(marker);
    }
    if (docEntry.dirty) {
      const dirty = document.createElement("span");
      dirty.className = "dirty-tab-marker";
      dirty.setAttribute("aria-hidden", "true");
      dirty.textContent = "•";
      tab.append(dirty);
    }
    const close = document.createElement("span");
    close.className = "tab-close";
    close.setAttribute("aria-hidden", "true");
    close.textContent = "×";
    tab.append(close);
    tab.addEventListener("click", (event) => {
      if (event.target?.closest?.(".tab-close")) requestCloseDocument(key);
      else activateDocument(key);
    });
    tab.addEventListener("keydown", (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      const keys = [...documents.keys()];
      const currentIndex = keys.indexOf(key);
      let nextIndex = currentIndex;
      if (event.key === "ArrowRight") nextIndex = (currentIndex + 1) % keys.length;
      else if (event.key === "ArrowLeft") nextIndex = (currentIndex - 1 + keys.length) % keys.length;
      else if (event.key === "Home") nextIndex = 0;
      else if (event.key === "End") nextIndex = keys.length - 1;
      else if (event.key === "Delete") {
        event.preventDefault();
        requestCloseDocument(key);
        return;
      } else return;
      event.preventDefault();
      const nextKey = keys[nextIndex];
      activateDocument(nextKey);
      fileTabs.children[nextIndex]?.focus();
    });
    fileTabs.append(tab);
    tabIndex += 1;
  }
  if (activeKey && documents.has(activeKey)) {
    const activeIndex = [...documents.keys()].indexOf(activeKey);
    editorHost.setAttribute("role", "tabpanel");
    editorHost.setAttribute("aria-labelledby", `open-file-tab-${activeIndex}`);
    editorHost.removeAttribute("aria-label");
  } else {
    editorHost.removeAttribute("role");
    editorHost.removeAttribute("aria-labelledby");
  }
}

const missingNote = "An unavailable file may exist only in this editor. Cancel and use Save copy to keep the text, or discard it.";

async function checkBeforeClose(entries) {
  const snapshot = project;
  if (!snapshot) return true;
  const paths = entries.map(entry => entry.path);
  const missing = await unavailableOnClose(snapshot, entries,
    (workspace, paths) => invoke("source_revisions", {workspace, paths}));
  if (project?.root !== snapshot.root || entries.some((entry, i) => entry.path !== paths[i] || documents.get(entry.key) !== entry)) return false;
  if (missing.size) {
    for (const entry of missing) entry.diskStatus = "unavailable";
    cancelPendingAutoGeneration();
    scheduleRecoverySnapshot();
    renderFileTabs();
    updateActions();
  }
  return true;
}

async function requestCloseDocument(key) {
  if (actionBusy) return;
  const docEntry = documents.get(key);
  if (!docEntry) return;
  if (docEntry.kind === "source" && (!await checkBeforeClose([docEntry]) || actionBusy || windowClose.pending || pendingCloseKey)) return;
  const missing = docEntry.diskStatus === "unavailable";
  if (!docEntry.dirty && !missing) {
    closeDocument(key);
    return;
  }
  pendingCloseKey = key;
  setLabel($("#close-tab-note"), missing ? missingNote : "This tab has unsaved changes. Save them before closing, or discard the in-memory edits.");
  $("#close-tab-save").disabled = missing;
  $("#close-tab-path").textContent = docEntry.path;
  $("#close-tab-dialog").showModal();
  $("#close-tab-cancel").focus();
}

async function saveAndClosePendingTab() {
  const key = pendingCloseKey;
  pendingCloseKey = null;
  $("#close-tab-dialog").close();
  const docEntry = documents.get(key);
  if (!docEntry) return;
  if (await saveSourceDocument(docEntry)) {
    closeDocument(key);
    try {
      await flushRecoverySnapshotForCurrentBuffers();
    } catch {
      appendLog("Could not update local recovery data after closing a saved tab.", { channel: "recovery", severity: "warning" });
      showToast("The source was saved, but the recovery snapshot could not be updated.", "warning");
    }
  }
}

async function discardAndClosePendingTab() {
  const key = pendingCloseKey;
  pendingCloseKey = null;
  $("#close-tab-dialog").close();
  if (!key) return;
  closeDocument(key);
  try {
    await flushRecoverySnapshotForCurrentBuffers();
  } catch {
    appendLog("Could not update local recovery data after closing a discarded tab.", { channel: "recovery", severity: "warning" });
    showToast("The tab was closed, but the recovery snapshot could not be updated.", "warning");
  }
}

function askWorkspaceTransition(action) {
  if (pendingWorkspaceDecision) return Promise.resolve("cancel");
  // Resolve the caller's promise directly on cancel so an immediate second
  // quit request cannot race an extra async promise adoption step.
  return new Promise((resolve, reject) => {
    prepareClosePrompt(action, resolve).catch(reject);
  });
}

async function prepareClosePrompt(action, resolve) {
  const sources = () => [...documents.values()].filter(entry => entry.kind === "source");
  const entries = sources();
  if (!await checkBeforeClose(entries) || entries.length !== sources().length || pendingWorkspaceDecision) {
    showToast("Open sources changed during close. Please try again.", "warning");
    return resolve("cancel");
  }
  const dirtySources = entries.filter(entry => entry.kind === "source" && (entry.dirty || entry.diskStatus === "unavailable"));
  if (!dirtySources.length) return resolve("continue");
  const isClosingApp = action === "Closing UC Studio";
  const missing = dirtySources.some(entry => entry.diskStatus === "unavailable");
  $("#unsaved-workspace-save").disabled = missing;
  $("#unsaved-workspace-message").textContent = missing ? uiText(missingNote) + " " + uiText("Discard applies to every file listed.") : isClosingApp
    ? uiText("UC Studio is closing. Save these changed source files or discard their unsaved edits before quitting.")
    : document.documentElement.lang === "de"
      ? uiText(action) + " werden die aktuellen Tabs geschlossen. Speichere oder verwirf zuerst die Änderungen."
    : `${action} will close the current editor tabs. Save or discard these changed source files first.`;
  setLabel($("#unsaved-workspace-save"), isClosingApp ? "Save and quit" : "Save and continue");
  setLabel($("#unsaved-workspace-discard"), isClosingApp ? "Discard and quit" : "Discard and continue");
  setLabel($("#unsaved-workspace-cancel"), isClosingApp ? "Stay in UC Studio" : "Stay here");
  const list = $("#unsaved-workspace-files");
  list.replaceChildren();
  for (const docEntry of dirtySources) {
    const item = document.createElement("li");
    item.textContent = docEntry.path + (docEntry.diskStatus === "unavailable" ? (document.documentElement.lang === "de" ? " · nicht verfügbar" : " · unavailable") : "");
    list.append(item);
  }
  $("#unsaved-workspace-dialog").showModal();
  pendingWorkspaceDecision = resolve;
  $("#unsaved-workspace-cancel").focus();
}

function settleWorkspaceTransition(choice) {
  const resolve = pendingWorkspaceDecision;
  if (!resolve) return;
  pendingWorkspaceDecision = null;
  $("#unsaved-workspace-dialog").close();
  resolve(choice);
}

async function prepareWorkspaceTransition(action) {
  const choice = await askWorkspaceTransition(action);
  try {
    if (choice === "save") {
      if (!(await saveDirtyDocuments())) return false;
      await clearRecoverySnapshotForCurrentWorkspace();
      return true;
    }
    if (choice === "discard") {
      await clearRecoverySnapshotForCurrentWorkspace();
      return true;
    }
    if (choice === "continue") {
      await clearRecoverySnapshotForCurrentWorkspace();
      return true;
    }
    return false;
  } catch (error) {
    appendLog("Could not clear local recovery data.", { channel: "recovery", severity: "error" });
    showToast("Could not clear the local recovery snapshot: " + String(error), "error");
    return false;
  }
}

function closeDocument(key) {
  const keys = [...documents.keys()];
  const index = keys.indexOf(key);
  if (index < 0) return;
  const wasActive = activeKey === key;
  const closing = documents.get(key);
  if (wasActive && editorView) rememberSourceView(editorView);
  closedTabs.remember(closing);
  documents.delete(key);
  if (closing.dirty) {
    validationSequence++;
    liveOutputs = null;
    previewState = "";
    previewError = null;
    refreshOutputTabs();
    renderTree();
    const remaining = dirtySource();
    if (remaining) scheduleLiveValidation(remaining, 0);
    else {
      cancelPendingAutoGeneration();
      liveDiagnostics = null;
      renderProblems();
    }
  } else if (closing.kind === "source" && dirtySource()) {
    scheduleLiveValidation(dirtySource(), 0);
  }
  scheduleRecoverySnapshot();
  if (!wasActive) {
    renderFileTabs();
    scheduleWorkspaceSessionSave();
    return;
  }
  const nextKey = keys[index + 1] || keys[index - 1];
  if (nextKey && documents.has(nextKey)) {
    activateDocument(nextKey);
    return;
  }
  activeKey = null;
  navigation.reset();
  sidePreview.hide();
  $("#preview-warning").hidden = true;
  if (editorView) editorView.destroy();
  editorView = null;
  editorHost.innerHTML = '<div class="welcome-screen"><div class="welcome-kicker">WORKSPACE READY</div><h1>No file open.</h1><p>Choose a source or generated preview in Explorer, or search with Ctrl/Cmd+P.</p><button id="empty-quick-open" class="button button-primary">Quick open</button></div>';
  bindTemplate(editorHost);
  $("#empty-quick-open").addEventListener("click", openQuickOpen);
  setLabel($("#active-path"), "No file open");
  setLabel($("#dirty-indicator"), "");
  $("#dirty-indicator").className = "";
  $(".language-tab[data-language='uc']").classList.remove("selected");
  $(".language-tab[data-language='target']").classList.remove("selected");
  renderFileTabs();
  renderTree();
  updateActions();
  scheduleWorkspaceSessionSave();
}

function returnToSource() {
  const active = documents.get(activeKey);
  if (!project) return;
  if (active?.kind === "source") return navigation.activate(active);
  const output = displayedOutputs().find(file => file.path === active?.path);
  const path = navigation.destination(project.files, documents, output);
  if (path) void openSource(path);
}

function lastClosedTab() {
  return project && closedTabs.next(project.files, displayedOutputs());
}

async function reopenClosedTab() {
  if (actionBusy || windowClose.pending || document.querySelector("dialog[open]")) return;
  const tab = lastClosedTab();
  if (!tab) return showToast("No recently closed tabs in this project.", "info");
  if (tab.kind === "source") await openSource(tab.path);
  else {
    const output = displayedOutputs().find(item => item.path === tab.path);
    if (output) openOutput(output);
  }
}

async function openSource(path) {
  const current = navigation.beginRead();
  let reading = false;
  try {
    const snapshot = project;
    const key = `source:${path}`;
    if (documents.has(key)) {
      activateDocument(key);
      return true;
    }
    reading = true;
    const contents = await invoke("read_source", { relativePath: path });
    reading = false;
    if (!current() || project !== snapshot) return false;
    if (documents.has(key)) {
      activateDocument(key);
      return true;
    }
    documents.set(key, closedTabs.restore(new SourceDocument(path, contents)));
    activateDocument(key);
    return true;
  } catch (error) {
    if (!reading || current()) showToast(String(error), "error");
    return false;
  }
}

function openOutput(output) {
  output = displayedOutputs().find(item => item.path === output.path);
  if (!output) {
    showToast("This file is not in the current preview. Save or generate to refresh the plan.", "info");
    return;
  }
  const key = `output:${output.path}`;
  documents.set(key, { key, kind: "output", path: output.path, target: previewTarget(output, project?.target), text: output.contents || "", dirty: false });
  activateDocument(key);
}

function activateDocument(key) {
  const docEntry = documents.get(key);
  if (!docEntry) return;
  showPane("editor");
  navigation.activate(docEntry);
  currentHints = {};
  currentSymbols = {};
  activeKey = key;
  revealDocumentInTree(docEntry);
  $("#active-path").textContent = docEntry.path;
  setLabel($("#dirty-indicator"), docEntry.dirty ? "Unsaved" : docEntry.kind === "output" ? previewLabel(docEntry) : "");
  $("#dirty-indicator").className = docEntry.dirty ? "unsaved-label" : "";
  $(".language-tab[data-language='uc']").classList.toggle("selected", docEntry.kind === "source");
  $(".language-tab[data-language='target']").classList.toggle("selected", docEntry.kind === "output");
  const activeOutput = docEntry.kind === "output" ? displayedOutputs().find((output) => output.path === docEntry.path) : null;
  if (activeOutput?.target && project?.targets?.includes(activeOutput.target)) {
    const targetChanged = editorTarget !== activeOutput.target;
    editorTarget = activeOutput.target;
    $("#workspace-target").value = editorTarget;
    showEditorTarget();
    if (targetChanged) {
      clearReferenceResults();
      refreshGraph();
    }
  }
  const activeTarget = docEntry.target || editorTarget || project?.target || "python";
  $(".target-tab").textContent = activeTarget[0].toUpperCase() + activeTarget.slice(1);
  renderTree();
  if (editorView) {
    rememberSourceView(editorView);
    editorView.destroy();
  }
  editorHost.replaceChildren();
  const editorPane = document.createElement("div");
  editorPane.className = "code-editor";
  editorHost.append(editorPane);
  const isSource = docEntry.kind === "source";
  const tab = isSource ? resumeSource(docEntry) : {doc:docEntry.text, extension:[]};
  let renderTrail;
  editorView = new EditorView({
    scrollTo: tab.scrollTo,
    dispatchTransactions(transactions, view) {
      const conflict = isSource && relatedConflict(documents, docEntry, transactions);
      if (conflict) {
        showToast(`Project edit stopped. ${conflict} changed or closed. No files were edited.`, "warning");
        return;
      }
      view.update(transactions);
    },
    state: EditorState.create({
      doc: tab.doc,
      selection: tab.selection,
      extensions: [
        tab.extension,
        lineNumbers(),
        overview.of(showMinimap ? minimap(editorHost) : []),
        multipleCursors,
        editorSearch,
        foldGutter(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        drawSelection(),
        bracketMatching(),

        isSource ? [
          ucLanguage, codeColors, typeHints, semanticHighlighting, ucHoverTooltip, history(), relatedHistory, indentOnInput(), indentUnit.of("    "), closeBrackets(),
          signatureHelp(async (view, pos) => {
            const response = await requestEditorFeature("signatureHelp", view, pos);
            return editorView === view && response?.target === editorTarget ? response?.result : null;
          }),
          autocompletion({ override: [sourceSnippets, ucCompletions], activateOnTypingDelay: 180 }),
          keymap.of([
            { key: "F12", run: (view) => jumpToDefinition(view) },
            { key: "Alt-F12", run: showGeneratedStatement },
            { key: "Mod-.", run: quickFix },
            { key: "Shift-Alt-f", run: formatDocument },
            { key: "F2", run: (view) => beginRename(view) },
            { key: "Shift-F12", run: (view) => showReferences(view) },
            ...closeBracketsKeymap, ...historyKeymap, indentWithTab,
          ]),
          EditorView.domEventHandlers({
            mousedown(event, view) {
              if (!(event.ctrlKey || event.metaKey) || event.button !== 0) return false;
              const position = view.posAtCoords({ x: event.clientX, y: event.clientY });
              if (position === null) return false;
              event.preventDefault();
              return jumpToDefinition(view, position);
            },
          }),
        ] : [previewLanguage, previewNavigation(jumpFromPreview, docEntry.path)],
        keymap.of([...foldKeymap, ...defaultKeymap]),
        EditorView.lineWrapping,
        editorEditability.of(editorAccess(docEntry.kind === "source" && !actionBusy)),
        diagnosticsField,
        EditorView.theme({
          "&": { height: "100%", backgroundColor: "var(--ui-panel, #151a1c)", color: "var(--ui-text, #dce4e2)" },
          ".cm-content": { caretColor: "var(--ui-accent, #a9d892)", fontFamily: "'Cascadia Code', 'JetBrains Mono', Consolas, monospace", fontSize: "13px", lineHeight: "1.7" },
          ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--ui-accent, #a9d892)" },
          ".cm-gutters": { backgroundColor: "var(--ui-panel, #151a1c)", color: "var(--ui-muted, #687672)", border: "none" },
          ".cm-activeLineGutter": { backgroundColor: "var(--ui-raised, #20282a)", color: "var(--ui-text, #dce4e2)" },
          ".cm-activeLine": { backgroundColor: "var(--ui-panel, #1a2123)" },
          "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "var(--ui-selected, #334239)" },
        }, { dark: true }),
        EditorView.updateListener.of((update) => {
          const cursorContextChanged = update.selectionSet || update.docChanged ||
            (isSource && syntaxTree(update.startState) !== syntaxTree(update.state));
          if (cursorContextChanged || update.viewportChanged) renderTrail?.();
          if (splitEnabled && isSource && project?.split === "function" && cursorContextChanged) {
            sidePreview.follow(sourceLocation(update.state, docEntry.path));
          }
          if (!update.docChanged || docEntry.kind !== "source") return;
          for (const tr of update.transactions) for (const effect of tr.effects) {
            if (!effect.is(relatedEdits)) continue;
            if (!applyRelated(documents,effect.value)) {
              showToast("Other sources changed during a project edit. Review the affected files.", "warning");
            }
            renderFileTabs();
          }
          currentHints = {};
          currentSymbols = {};
          const wasDirty = docEntry.dirty;
          const reviewRequired = update.transactions.some(tr =>
            tr.isUserEvent("input.merge") || tr.isUserEvent("input.recovery"));
          docEntry.applyEditorChange(update.startState.doc, update.state.doc, reviewRequired);
          bindSourceView(update.view, docEntry);
          if (currentReferenceResults) clearReferenceResults();
          if (!wasDirty || !diagnosticsInvalidated || !liveDiagnostics) clearLiveDiagnostics();
          if (wasDirty !== docEntry.dirty) {
            setLabel($("#dirty-indicator"), docEntry.dirty ? "Unsaved" : "");
            $("#dirty-indicator").className = docEntry.dirty ? "unsaved-label" : "";
            renderFileTabs();
            updateActions();
            scheduleWorkspaceSessionSave();
          }
          scheduleRecoverySnapshot();
          if (!docEntry.dirty && !dirtySource()) {
            cancelPendingAutoGeneration();
            if (autoGenerateEnabled && !diskConflict()) setAutoGenerateStatus("Auto Generate is ready");
            liveOutputs = null;
            previewState = "";
            previewError = null;
            refreshOutputTabs();
            renderTree();
          } else if (autoGenerateEnabled) {
            beginAutoGenerationDebounce();
          }
          scheduleLiveValidation(docEntry);
        }),
      ],
    }),
    parent: editorPane,
  });
  if (isSource) bindSourceView(editorView, docEntry);
  renderTrail = breadcrumbRenderer($("#active-path"), docEntry.path, editorView, isSource);
  renderTrail();
  renderSidePreview();
  if (!isSource) {
    const view = editorView;
    void highlightPreview(view, activeTarget, () => editorView === view).catch(() => {
      if (editorView === view) showToast("Syntax highlighting unavailable. Showing plain text.", "warning");
    });
  }
  renderFileTabs();
  updateActions();
  scheduleWorkspaceSessionSave();
  if (docEntry.diagnostics?.length) {
    editorView.dispatch({ effects: setDiagnosticsEffect.of(docEntry.diagnostics) });
  }
  if (isSource) scheduleLiveValidation(docEntry, 0, false, { navigation: true });
  else validationTimer.flush();
  editorView.focus();
}

function revealDocumentInTree(docEntry) {
  const section = docEntry.kind === "source" ? "source" : "output";
  const segments = docEntry.path.replaceAll("\\", "/").split("/").filter(Boolean);
  segments.pop();
  let directory = "";
  for (const segment of segments) {
    directory = directory ? `${directory}/${segment}` : segment;
    collapsedTreeFolders.delete(`${section}:${directory}`);
  }
}

async function ucCompletions(context) {
  if (!context.explicit && insideStringOrComment(context.state, context.pos)) return null;
  const word = context.matchBefore(/[\w@]*/);
  if (!word || (word.from === word.to && !context.explicit)) return null;
  const fallback = ["model", "fn", "let", "var", "return", "if", "else", "while", "import", "export", "true", "false", "print", "length", "arrayAppend", "assert", "dbGet", "dbPage", "dbKeys", "dbInsert", "dbUpdate", "dbDelete", "Int", "Bool", "String", "@target", "@api", "@post", "@test", "@folder", "@file"];
  const docEntry = documents.get(activeKey);
  if (!project || docEntry?.kind !== "source") {
    return { from: word.from, options: fallback.map((label) => ({ label, type: "keyword" })) };
  }
  const line = context.state.doc.lineAt(context.pos);
  const target = editorTarget || project.target;
  try {
    if (context.aborted || context.state.doc !== editorView?.state.doc) return null;
    const overrides = otherSources(documents, docEntry);
    const items = await invoke("complete_source", {
      relativePath: docEntry.path,
      contents: docEntry.text,
      line: line.number - 1,
      character: context.pos - line.from,
      target,
      overrides,
    });
    if (context.aborted || editorTarget !== target || activeKey !== docEntry.key || context.state.doc !== editorView?.state.doc) return null;
    const options = new Map(fallback.map((label) => [label, { label, type: "keyword" }]));
    for (const item of items) {
      if (!item.label) continue;
      options.set(item.label, {
        label: item.label,
        detail: item.detail,
        info: plainDocs(item),
        type: item.kind === 3 ? "function" : item.kind === 6 ? "variable" : "keyword",
      });
    }
    return { from: word.from, options: [...options.values()], validFor: /^@?\w*$/ };
  } catch {
    return { from: word.from, options: fallback.map((label) => ({ label, type: "keyword" })) };
  }
}

async function refreshProject({ selectOutput = false } = {}) {
  if (!project) return;
  setBusy(true, "Refreshing project plan…");
  try {
    const snapshot = await invoke("preview_project");
    renderProject(snapshot);
    if (selectOutput && snapshot.outputs.length) openOutput(snapshot.outputs.find((output) => output.target === editorTarget) || snapshot.outputs[0]);
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
}

async function saveActiveDocument() {
  return saveSourceDocument(documents.get(activeKey));
}

async function reviewDiskChange() {
  const entry = documents.get(activeKey);
  if (!entry?.diskStatus || actionBusy || !project) return;
  const snapshot = project;
  const view = editorView;
  const { path, savedText, text, dirty } = entry;
  const current = () => project === snapshot && view === editorView && documents.get(activeKey) === entry &&
    entry.path === path && entry.savedText === savedText && entry.text === text && entry.dirty === dirty;
  const read = () => invoke("read_source", {relativePath:path});
  cancelPendingAutoGeneration();
  try {
    const [disk, { compare }, merge] = await Promise.all([read(), import("./compare.js"), import("./source-merge.js")]);
    if (!current() || actionBusy || document.querySelector("dialog[open]")) return;
    if (disk === savedText) {
      entry.diskStatus = "";
      renderFileTabs();
      updateActions();
      return;
    }
    const approved = await new Promise(resolve => compare($("#compare-dialog"), {
      path, before:text, after:disk, diskReview:{label:dirty ? "Review merge…" : "Reload from disk", resolve},
    }));
    if (!approved || !current() || actionBusy) return;
    const combined = dirty ? await merge.reviewMerge($("#merge-dialog"), path, merge.mergePlan(savedText, text, disk)) : disk;
    if (combined === null || !current() || actionBusy) return;
    if (await read() !== disk || !current() || actionBusy) {
      throw new Error("Source changed during review. Compare again.");
    }
    if (dirty) {
      merge.applyMerge(view, combined);
      cancelPendingAutoGeneration();
    } else {
      entry.text = disk;
    }
    entry.savedText = disk;
    entry.diskStatus = "";
    entry.diagnostics = [];
    clearLiveDiagnostics();
    if (dirty) {
      renderFileTabs();
      updateActions();
      scheduleRecoverySnapshot();
      scheduleLiveValidation(entry, 0);
    } else {
      const pos = view.state.selection.main.head;
      activateDocument(entry.key);
      editorView.dispatch({ selection:{anchor:Math.min(pos, editorView.state.doc.length)}, scrollIntoView:true });
      await refreshProject();
      if (documents.get(activeKey) === entry) scheduleLiveValidation(entry, 0);
    }
    showToast(dirty ? "Merged into the editor. Save separately." : "Reloaded from disk.", "success");
  } catch (error) {
    if (project === snapshot) showToast(String(error), "error");
  }
}

async function saveOrMerge(entries) {
  const workspace = project.root;
  const edits = entries.map(entry => ({path: entry.path, expected: entry.savedText, contents: entry.text}));
  // Capture all pending buffers, including those outside a single-tab save,
  // before the first source write, even inside the normal 750 ms delay.
  try {
    await flushRecoverySnapshotForCurrentBuffers();
  } catch (error) {
    appendLog("Could not checkpoint drafts before saving. " + String(error), {channel:"recovery", severity:"warning"});
    showToast("Saving without a fresh recovery copy. Check the Console.", "warning");
  }
  if (workspace !== project?.root || entries.some((entry, i) => documents.get(entry.key) !== entry ||
      entry.savedText !== edits[i].expected || entry.text !== edits[i].contents)) {
    throw new Error("Sources changed during recovery backup. Review and save again.");
  }
  const report = await invoke("save_sources", {edits});
  if (report.project) {
    entries.forEach((entry, index) => {
      entry.savedText = edits[index].contents;
      entry.diskStatus = "";
      entry.dirty = entry.text !== entry.savedText;
      if (!entry.dirty) entry.recovered = false;
    });
    return report;
  }
  const index = edits.findIndex(edit => edit.path === report.path);
  if (index < 0 || typeof report.disk !== "string") throw new Error("Unexpected source save response.");
  const entry = entries[index];
  const {expected, contents} = edits[index];
  cancelPendingAutoGeneration();
  const { mergePlan, reviewMerge, applyMerge } = await import("./source-merge.js");
  const parts = mergePlan(expected, contents, report.disk);
  const merged = await reviewMerge($("#merge-dialog"), entry.path, parts);
  if (merged === null) return null;
  if (await invoke("read_source", {relativePath:entry.path}) !== report.disk ||
      workspace !== project?.root || documents.get(entry.key) !== entry ||
      entry.savedText !== expected || entry.text !== contents) {
    throw new Error("Source changed while reviewing. Save again to compare the latest text.");
  }
  if (activeKey !== entry.key) activateDocument(entry.key);
  applyMerge(editorView, merged);
  entry.savedText = report.disk;
  entry.diskStatus = "";
  renderFileTabs();
  cancelPendingAutoGeneration();
  scheduleRecoverySnapshot();
  showToast("Merge applied to the editor. Review and save again to continue.", "info");
  return null;
}

async function saveSourceDocument(docEntry) {
  if (!docEntry || docEntry.kind !== "source" || !docEntry.dirty) return true;
  setBusy(true, `Saving ${docEntry.path}…`);
  try {
    const report = await saveOrMerge([docEntry]);
    if (!report) return false;
    const snapshot = report.project;
    renderProject(snapshot);
    renderFileTabs();
    if (!docEntry.dirty) invalidateAgentPreviewForSavedPaths([docEntry.path]);
    scheduleWorkspaceSessionSave();
    scheduleRecoverySnapshot();
    scheduleLiveValidation(docEntry, 0);
    if (activeKey === docEntry.key) setLabel($("#dirty-indicator"), docEntry.dirty ? "Changed during save" : "Saved");
    const message = docEntry.dirty
      ? `${docEntry.path} changed while saving. Save it again before continuing.`
      : report.history_warning
        ? `Saved ${docEntry.path}, but ${report.history_warning}.`
        : snapshot.plan_valid ? `Saved ${docEntry.path}. Generation preview refreshed.` : `Saved ${docEntry.path}. Compiler diagnostics updated.`;
    if (report.history_warning) appendLog(`Source history warning for ${docEntry.path}: ${report.history_warning}`, { channel: "workspace", severity: "warning" });
    showToast(message, docEntry.dirty || !snapshot.plan_valid || Boolean(report.history_warning) ? "warning" : "success");
    return !docEntry.dirty;
  } catch (error) {
    showToast(String(error), "error");
    return false;
  } finally {
    setBusy(false);
  }
}

async function saveDirtyDocuments({ keepBusy = false } = {}) {
  const dirtyDocuments = [...documents.values()].filter((entry) => entry.kind === "source" && entry.dirty);
  if (!dirtyDocuments.length) return true;
  setBusy(true, `Saving ${dirtyDocuments.length} changed source file${dirtyDocuments.length === 1 ? "" : "s"}…`);
  try {
    const report = await saveOrMerge(dirtyDocuments);
    if (!report) {
      renderFileTabs();
      scheduleRecoverySnapshot();
      return false;
    }
    renderProject(report.project);
    renderFileTabs();
    invalidateAgentPreviewForSavedPaths(dirtyDocuments.map(entry => entry.path));
    scheduleWorkspaceSessionSave();
    scheduleRecoverySnapshot();
    scheduleLiveValidation(documents.get(activeKey), 0);
    if (report.history_warning) {
      appendLog(report.history_warning, { channel: "workspace", severity: "warning" });
      showToast("Sources saved with history warnings. " + report.history_warning, "warning");
    }
    if (dirtySource()) {
      showToast("Edits changed during save. Review and save again.", "warning");
      return false;
    }
    return true;
  } catch (error) {
    showToast(String(error), "error");
    return false;
  } finally {
    if (!keepBusy) setBusy(false);
  }
}

async function openSourceHistory() {
  const docEntry = documents.get(activeKey);
  if (!project || actionBusy || !docEntry || docEntry.kind !== "source") return;
  const workspaceRoot = project.root;
  const documentKey = docEntry.key;
  try {
    if (!sourceHistoryControllerPromise) {
      sourceHistoryControllerPromise = import("./source-history.js")
        .then(({ createSourceHistoryController }) => {
          sourceHistoryController = createSourceHistoryController({
            invoke,
            getContext: () => ({
              projectRoot: project?.root,
              docEntry: documents.get(activeKey),
              actionBusy,
            }),
            redactError: redactLogSecrets,
            loadIntoEditor: loadSourceHistoryVersionIntoEditor,
            onClose: updateActions,
          });
          return sourceHistoryController;
        })
        .catch((error) => {
          sourceHistoryControllerPromise = null;
          throw error;
        });
    }
    const controller = await sourceHistoryControllerPromise;
    if (project?.root !== workspaceRoot || documents.get(activeKey)?.key !== documentKey) return;
    await controller.open();
  } catch (error) {
    showToast(`Could not load file history: ${redactLogSecrets(String(error))}`, "error");
  }
}

function loadSourceHistoryVersionIntoEditor(version) {
  const docEntry = documents.get(activeKey);
  if (!docEntry || docEntry.kind !== "source" || !version) return false;
  if (docEntry.dirty) {
    showToast("Save or discard the current edits before loading a historical version.", "warning");
    return false;
  }
  if (docEntry.path !== version.path) {
    showToast("The selected history version does not match the active source file.", "error");
    return false;
  }
  const contents = version.contents;
  const changed = docEntry.text !== contents;
  if (docEntry.text !== contents) {
    docEntry.text = contents;
    docEntry.dirty = true;
    if (editorView && activeKey === docEntry.key) {
      editorView.dispatch({ changes: { from: 0, to: editorView.state.doc.length, insert: contents } });
    }
    clearLiveDiagnostics();
    scheduleLiveValidation(docEntry, 0);
  }
  renderFileTabs();
  updateActions();
  scheduleWorkspaceSessionSave();
  showToast(changed ? "Historical version loaded into the editor; review and save it to restore the file." : "The selected version already matches the saved file.", changed ? "warning" : "info");
  return true;
}

async function previewGeneration() {
  if (!project) return;
  const unsaved = dirtySource();
  if (unsaved) {
    scheduleLiveValidation(unsaved, 0, activeKey);
    return;
  }
  setBusy(true, "Generating write-free preview…");
  try {
    const snapshot = await invoke("preview_project");
    renderProject(snapshot);
    const active = documents.get(activeKey);
    const file = preferredFile(targetFiles(snapshot.outputs, editorTarget), active?.path, currentSourceLocation());
    if (file && active?.path !== file.path && (!splitEnabled || active?.kind !== "source")) openOutput(file);
    document.querySelector(".dock-tab[data-panel='problems']").click();
    const hasConflicts = hasOutputConflicts(snapshot);
    showToast(
      !snapshot.plan_valid ? "Preview found compiler errors. No files were written." : hasConflicts ? "Preview is ready; resolve output conflicts before generating." : "Generated preview is ready. No files were written.",
      !snapshot.plan_valid || hasConflicts ? "warning" : "success",
    );
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
}

async function generateFiles(reverseBaseline = false) {
  if (actionBusy || !project) return;
  cancelPendingAutoGeneration();
  const source = dirtySource();
  setBusy(true, source ? "Checking unsaved sources…" : "Generating project files…");
  try {
    if (source) {
      validationTimer.cancel();
      const check = await enqueueLiveValidation({
        docEntry: source, workspaceRoot: project.root, request: ++validationSequence,
      });
      if (!check?.isCurrent()) {
        showToast("Could not verify the current edits. No sources saved. Try Generate again.", "warning");
        return;
      }
      const error = check.diagnostics.find(item => item.severity === "error");
      if (error) {
        const message = "Generation stopped. Edits remain unsaved.";
        appendLog([message, relativeSourcePath(error), error.code, error.message].filter(Boolean).join(" · "),
          { channel: "build", severity: "error" });
        document.querySelector(".dock-tab[data-panel='problems']").click();
        showToast(message, "warning");
        return;
      }
      if (!(await saveDirtyDocuments({ keepBusy: true }))) return;
    }
    if (!project || !project.plan_valid || hasOutputConflicts(project)) {
      showToast(project && !project.plan_valid ? "Resolve compiler errors before generating files." : "Resolve output conflicts before generating files.", "warning");
      return;
    }
    if (source) setBusy(true, "Generating project files…");
    const report = await invoke("build_project", { reverseBaseline: reverseBaseline === true });
    renderProject(report.project);
    const { summary, log } = describeBuild(report);
    appendLog(log, {
      channel: "build",
      severity: report.success ? "info" : "error",
    });
    document.querySelector(".dock-tab[data-panel='logs']").click();
    showToast(summary, report.success ? "success" : "error");
  } catch (error) {
    appendLog(String(error), { channel: "build", severity: "error" });
    document.querySelector(".dock-tab[data-panel='logs']").click();
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
}

async function chooseProject() {
  const selected = await open({ directory: true, multiple: false });
  if (typeof selected !== "string") return;
  await loadProject(selected);
}

async function loadProject(path, savedSession = null, startup = false) {
  if (!(await prepareWorkspaceTransition("Opening another project"))) return;
  setBusy(true, "Opening project…");
  let openedRoot = null;
  try {
    await flushWorkspaceSessionSave();
    const snapshot = await invoke("open_project", { path });
    openedRoot = snapshot.root;
    recent.remember(snapshot, startup);
    const matchingSession = savedSession?.root === snapshot.root ? savedSession : null;
    const availableOutputs = new Map(snapshot.outputs.map((output) => [output.path, output]));
    const seenFiles = new Set();
    const restoreFiles = (Array.isArray(matchingSession?.open_files) ? matchingSession.open_files : [])
      .filter((file) => file && typeof file.path === "string" && (
        (file.kind === "source" && snapshot.files.includes(file.path)) ||
        (file.kind === "output" && availableOutputs.has(file.path))
      ))
      .filter((file) => {
        const key = `${file.kind}:${file.path}`;
        if (seenFiles.has(key)) return false;
        seenFiles.add(key);
        return true;
      })
      .slice(0, 128);
    const dirtyPaths = [...new Set((Array.isArray(matchingSession?.dirty_sources) ? matchingSession.dirty_sources : [])
      .filter((sourcePath) => typeof sourcePath === "string" && restoreFiles.some((file) => file.kind === "source" && file.path === sourcePath)))];
    resetOpenDocuments();
    collapsedTreeFolders.clear();
    renderProject(snapshot);
    restoringOpenFiles = true;
    try {
      for (const file of restoreFiles) {
        if (file.kind === "source") await openSource(file.path);
        else openOutput(availableOutputs.get(file.path));
      }
      const activeFile = matchingSession?.active_file;
      if (activeFile && restoreFiles.some((file) => file.kind === activeFile.kind && file.path === activeFile.path)) {
        if (activeFile.kind === "source") await openSource(activeFile.path);
        else openOutput(availableOutputs.get(activeFile.path));
      } else if (!restoreFiles.length && snapshot.files.length) {
        await openSource(snapshot.files[0]);
      }
    } finally {
      restoringOpenFiles = false;
    }
    scheduleWorkspaceSessionSave();
    showToast(`Opened ${snapshot.name}`, "success");
    if (dirtyPaths.length) {
      showToast(`Previous session had unsaved edits in ${dirtyPaths.length} source file${dirtyPaths.length === 1 ? "" : "s"}. UC Studio reopened the last saved contents from disk.`, "warning");
    }
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
  if (openedRoot) await offerRecoveryForWorkspace(openedRoot);
}

function showEditorTarget() {
  const label = uiText(project.targets?.length > 1 ? "Editor target" : "Target");
  const framework = project.framework === "fastapi" ? " · FastAPI" : project.framework === "flask" ? " · Flask" : "";
  $("#footer-target").textContent = `${label}: ${editorTarget}${framework}`;
}

function openCreateDialog(example = false) {
  const defaults = setupDefaults.read();
  $("#new-framework").value = "";
  pendingCreateLocation = defaults.folder || null;
  if (pendingCreateLocation) $("#create-location").textContent = pendingCreateLocation;
  else setLabel($("#create-location"), "Choose a parent folder");
  $("#new-target").value = defaults.target;
  $("#new-name").value = example === true ? "hello-uc" : "my-uc-project";
  $("#new-split-mode").value = "single";
  $("#new-generation").value = "manual";
  $("#new-git").checked = false;
  $("#new-source-root-enabled").checked = false;
  $("#new-source-root").value = "src";
  $("#new-source-root").disabled = true;
  document.querySelectorAll("[data-additional-target]").forEach((input) => { input.checked = false; });
  refreshCreateTargetChoices();
  $("#create-dialog").showModal();
}

function refreshCreateTargetChoices() {
  const template = $("#new-framework").value;
  const web = template !== "";
  const note = $("#framework-note");
  note.hidden = !web;
  note.textContent = uiText(template.endsWith("-catalog")
    ? "Python only, single module. Follow CATALOG.md to create the SQLite database and run the local catalog."
    : "Python only, single module. Generate first, then follow README.md to install dependencies and run the local API.");
  for (const [selector, value] of [["#new-target", "python"], ["#new-split-mode", "single"]]) {
    const field = $(selector);
    if (web && !field.disabled) field.dataset.previous = field.value;
    if (web) field.value = value;
    else if (field.disabled && field.dataset.previous) field.value = field.dataset.previous;
    field.disabled = web;
  }
  const defaultTarget = $("#new-target").value;
  document.querySelectorAll("[data-additional-target]").forEach((input) => {
    const isDefault = input.value === defaultTarget;
    if (web && input.dataset.previous === undefined) input.dataset.previous = String(input.checked);
    else if (!web && input.dataset.previous) {
      input.checked = input.dataset.previous === "true";
      delete input.dataset.previous;
    }
    input.disabled = web || isDefault;
    if (web || isDefault) input.checked = false;
    input.closest(".target-choice")?.classList.toggle("default-target", isDefault);
    input.title = uiText(web ? "This template uses Python only." : isDefault ? "This is the default/editor target." : "Add this backend to the project.");
  });
}

function openQuickOpen() {
  if (!project) return;
  const dialog = $("#quick-open-dialog");
  if (dialog.open) return;
  $("#quick-open-query").value = "";
  quickOpenIndex = 0;
  renderQuickOpenResults(true);
  const active = documents.get(activeKey);
  if (active) {
    const activeIndex = quickOpenMatches.findIndex((entry) => entry.kind === active.kind && entry.path === active.path);
    if (activeIndex >= 0) quickOpenIndex = activeIndex;
  }
  renderQuickOpenResults();
  dialog.showModal();
  $("#quick-open-query").focus();
  $("#quick-open-query").select();
}

function renderQuickOpenResults(resetIndex = false) {
  const results = $("#quick-open-results");
  results.replaceChildren();
  if (!project) return;
  const query = $("#quick-open-query").value.trim().toLowerCase();
  const entries = [
    ...project.files.map((path) => ({ kind: "source", path })),
    ...displayedOutputs().map((output) => ({ kind: "output", path: output.path, output })),
  ].filter((entry) => entry.path.toLowerCase().includes(query))
    .sort((left, right) => left.path.localeCompare(right.path) || left.kind.localeCompare(right.kind));
  quickOpenMatches = entries.slice(0, 200);
  if (resetIndex) quickOpenIndex = 0;
  if (!quickOpenMatches.length) {
    quickOpenIndex = -1;
    const empty = document.createElement("div");
    empty.className = "quick-open-empty";
    setLabel(empty, "No matching project files.");
    results.append(empty);
    return;
  }
  quickOpenIndex = Math.max(0, Math.min(quickOpenIndex, quickOpenMatches.length - 1));
  quickOpenMatches.forEach((entry, index) => {
    const option = document.createElement("button");
    option.className = "quick-open-option";
    option.type = "button";
    option.setAttribute("role", "option");
    option.setAttribute("aria-selected", String(index === quickOpenIndex));
    option.dataset.index = String(index);
    option.title = entry.path;
    const kind = document.createElement("span");
    kind.className = `quick-open-kind ${entry.kind}`;
    kind.textContent = entry.kind === "source" ? "UC" : targetGlyph(entry.output?.target || project.target);
    const label = document.createElement("span");
    label.className = "quick-open-path";
    label.textContent = entry.path;
    option.append(kind, label);
    if (entry.kind === "source" && project.excluded.includes(entry.path)) {
      const badge = document.createElement("span");
      badge.className = "excluded-badge";
      badge.textContent = "excluded";
      option.append(badge);
    } else if (entry.kind === "output") {
      const status = document.createElement("span");
      status.className = `output-status ${entry.output.status}`;
      status.textContent = entry.output.status;
      option.append(status);
    }
    option.addEventListener("click", () => openQuickOpenEntry(entry));
    results.append(option);
  });
  results.querySelector("[aria-selected='true']")?.scrollIntoView?.({ block: "nearest" });
}

function moveQuickOpenSelection(delta) {
  if (!quickOpenMatches.length) return;
  const optionHadFocus = Boolean(document.activeElement?.closest?.(".quick-open-option"));
  quickOpenIndex = (quickOpenIndex + delta + quickOpenMatches.length) % quickOpenMatches.length;
  const options = $("#quick-open-results").querySelectorAll(".quick-open-option");
  options.forEach((option, index) => option.setAttribute("aria-selected", String(index === quickOpenIndex)));
  options[quickOpenIndex]?.scrollIntoView?.({ block: "nearest" });
  if (optionHadFocus) options[quickOpenIndex]?.focus();
}

function openQuickOpenEntry(entry) {
  $("#quick-open-dialog").close();
  if (entry.kind === "source") return openSource(entry.path);
  if (entry.output) openOutput(entry.output);
}

function openFindInFiles() {
  if (!project || actionBusy) return;
  const dialog = $("#project-search-dialog");
  if (dialog.open) return;
  const active = documents.get(activeKey);
  const selection = active?.kind === "source" && editorView
    ? editorView.state.sliceDoc(editorView.state.selection.main.from, editorView.state.selection.main.to)
    : "";
  const query = selection && !/[\r\n]/.test(selection) && selection.length <= 128 ? selection : "";
  $("#project-search-query").value = query;
  projectSearchSequence += 1;
  projectSearchMatches = [];
  projectSearchIndex = 0;
  projectSearchLastQuery = "";
  $("#project-search-submit").disabled = false;
  setLabel($("#project-search-summary"), "Enter text, then press Enter to search. Open unsaved buffers are included.");
  renderProjectSearchResults();
  dialog.showModal();
  $("#project-search-query").focus();
  $("#project-search-query").select();
}

async function searchProjectSources() {
  const query = $("#project-search-query").value;
  if (!project || actionBusy) return;
  if (!query.trim()) {
    setLabel($("#project-search-summary"), "Enter text to search for.");
    $("#project-search-query").focus();
    return;
  }
  const sequence = ++projectSearchSequence;
  const workspaceRoot = project.root;
  const openSourceSnapshots = Object.fromEntries([...documents.values()]
    .filter((entry) => entry.kind === "source" && project.sources.includes(entry.path))
    .map((entry) => [entry.path, entry.text]));
  const overrides = Object.fromEntries([...documents.values()]
    .filter((entry) => entry.kind === "source" && entry.dirty && project.sources.includes(entry.path))
    .map((entry) => [entry.path, entry.text]));
  $("#project-search-submit").disabled = true;
  setLabel($("#project-search-summary"), "Searching included source files…");
  projectSearchMatches = [];
  renderProjectSearchResults();
  try {
    const options = {
      matchCase: $("#project-search-case").checked,
      wholeWord: $("#project-search-word").checked,
      regex: $("#project-search-regex").checked,
    };
    const result = await invoke("search_project_sources", { query, options, overrides });
    if (sequence !== projectSearchSequence || project?.root !== workspaceRoot) return;
    const changedBuffer = Object.entries(openSourceSnapshots).some(([path, text]) => documents.get(`source:${path}`)?.text !== text);
    if (changedBuffer) {
      projectSearchLastQuery = "";
      setLabel($("#project-search-summary"), "A source buffer changed during the search. Search again to refresh the results.");
      return;
    }
    projectSearchMatches = Array.isArray(result.matches) ? result.matches : [];
    projectSearchIndex = 0;
    projectSearchLastQuery = query;
    const resultCount = projectSearchMatches.length;
    let summary = `Found ${resultCount} match${resultCount === 1 ? "" : "es"} in ${result.scanned_files} included source file${result.scanned_files === 1 ? "" : "s"}.`;
    if (result.truncated) summary += ` ${result.truncation_reason || "Results are partial."}`;
    $("#project-search-summary").textContent = summary;
    renderProjectSearchResults();
  } catch (error) {
    if (sequence === projectSearchSequence) {
      projectSearchLastQuery = "";
      $("#project-search-summary").textContent = `Search failed: ${String(error)}`;
      renderProjectSearchResults();
    }
  } finally {
    if (sequence === projectSearchSequence) $("#project-search-submit").disabled = false;
  }
}

function renderProjectSearchResults() {
  const results = $("#project-search-results");
  results.replaceChildren();
  if (!projectSearchMatches.length) {
    const empty = document.createElement("div");
    empty.className = "quick-open-empty";
    empty.textContent = projectSearchLastQuery ? "No matching text in included UC source files." : "Run a search to see matches.";
    results.append(empty);
    return;
  }
  projectSearchIndex = Math.max(0, Math.min(projectSearchIndex, projectSearchMatches.length - 1));
  projectSearchMatches.forEach((match, index) => {
    const option = document.createElement("button");
    option.className = "quick-open-option project-search-option";
    option.type = "button";
    option.setAttribute("role", "option");
    option.setAttribute("aria-selected", String(index === projectSearchIndex));
    option.dataset.index = String(index);
    option.title = `${match.path}:${match.line + 1}:${match.character + 1}`;
    const location = document.createElement("span");
    location.className = "project-search-location";
    location.textContent = `${match.path}:${match.line + 1}:${match.character + 1}`;
    const snippet = document.createElement("span");
    snippet.className = "project-search-snippet";
    snippet.textContent = match.snippet;
    option.append(location, snippet);
    option.addEventListener("click", () => openProjectSearchMatch(match));
    results.append(option);
  });
  results.querySelector("[aria-selected='true']")?.scrollIntoView?.({ block: "nearest" });
}

function moveProjectSearchSelection(delta) {
  if (!projectSearchMatches.length) return;
  const optionHadFocus = Boolean(document.activeElement?.closest?.(".project-search-option"));
  projectSearchIndex = (projectSearchIndex + delta + projectSearchMatches.length) % projectSearchMatches.length;
  const options = $("#project-search-results").querySelectorAll(".project-search-option");
  options.forEach((option, index) => option.setAttribute("aria-selected", String(index === projectSearchIndex)));
  options[projectSearchIndex]?.scrollIntoView?.({ block: "nearest" });
  if (optionHadFocus) options[projectSearchIndex]?.focus();
}

async function openProjectSearchMatch(match) {
  const query = projectSearchLastQuery;
  if (!query || !project?.sources.includes(match.path)) return;
  $("#project-search-dialog").close();
  if (!(await openSource(match.path)) || !editorView) return;
  const start = lspOffset(editorView.state, { line: match.line, character: match.character });
  const end = lspOffset(editorView.state, { line: match.line, character: match.end_character });
  if (start === null || end === null || end < start) {
    showToast("The source changed after the search. Run the search again.", "warning");
    return;
  }
  if (editorView.state.sliceDoc(start, end) !== match.match_text) {
    showToast("The source changed after the search. Run the search again.", "warning");
    return;
  }
  editorView.dispatch({ selection: EditorSelection.range(start, end), scrollIntoView: true });
  editorView.focus();
}

function availableCommands() {
  const active = documents.get(activeKey);
  const hasSource = active?.kind === "source";
  const hasOutputs = Boolean(displayedOutputs().length);
  const hasConflicts = hasOutputConflicts(project);
  return [
    { label: "Zoom in interface", category: "Settings", enabled: true, run: () => zoom(1) },
    { label: "Zoom out interface", category: "Settings", enabled: true, run: () => zoom(-1) },
    { label: "Reset interface zoom", category: "Settings", enabled: true, run: () => zoom(0) },
    { label: "Set up Studio…", category: "Settings", enabled: !actionBusy, run: openSetup },
    { label: "Appearance…", category: "Settings", enabled: true, run: openAppearance },
    { label: "Toolchains and versions…", category: "Build", enabled: !actionBusy, run: openToolchains },
    { label: "Recent projects…", category: "Workspace", enabled: !actionBusy, run: showRecent },
    { label: "Open project…", category: "Workspace", enabled: !actionBusy, run: chooseProject },
    { label: "Create project…", category: "Workspace", enabled: !actionBusy, run: openCreateDialog },
    { label: "Reopen closed tab", category: "Navigation", enabled: !actionBusy && Boolean(lastClosedTab()), run: reopenClosedTab },
    { label: "Quick open file…", category: "Navigation", enabled: Boolean(project) && !actionBusy, run: openQuickOpen },
    { label: "Find in files…", category: "Navigation", enabled: Boolean(project) && !actionBusy, run: openFindInFiles },
    { label: "Find in current file…", category: "Editor", enabled: Boolean(active), run: () => openSearchPanel(editorView) },
    { label: "Replace in current file…", category: "Editor", enabled: hasSource && !actionBusy, run: () => openReplace(editorView) },
    { label: "Next problem (F8)", category: "Navigation", enabled: Boolean(project) && !actionBusy, run: () => stepProblem(false) },
    { label: "Previous problem (Shift+F8)", category: "Navigation", enabled: Boolean(project) && !actionBusy, run: () => stepProblem(true) },
    { label: "Go to line…", category: "Navigation", enabled: Boolean(active), run: () => gotoLine(editorView) },
    { label: "Create UC source file…", category: "Explorer", enabled: Boolean(project?.source_root) && !actionBusy, run: openNewSourceDialog },
    { label: "Rename or move current UC file…", category: "Explorer", enabled: hasSource && (Boolean(project?.source_root) || project?.sources?.length === 1) && project.sources.includes(active.path) && !actionBusy, run: openFileRenameDialog },
    { label: "Delete current UC source…", category: "Explorer", enabled: hasSource && Boolean(project?.source_root) && project.sources.includes(active.path) && !actionBusy, run: openFileDeleteDialog },
    { label: "Save current source", category: "File", enabled: hasSource && Boolean(active.dirty) && !actionBusy, run: saveActiveDocument },
    { label: "Close current file", category: "File", enabled: Boolean(active) && !actionBusy, run: () => requestCloseDocument(activeKey) },
    { label: "Quit UC Studio (Ctrl/Cmd+Q)", category: "File", enabled: true, run: () => windowClose.request() },
    { label: "Open UC statement (Shift+F12)", category: "Navigation", enabled: active?.kind === "output" && !actionBusy, run: () =>
      jumpFromPreview(editorView, {path:active.path, line:editorView.state.doc.lineAt(editorView.state.selection.main.head).number}) },
    { label: "Run UC…", category: "Build", enabled: Boolean(project) && !actionBusy, run: () => direct.open() },
    { label: "Preview generation", category: "Build", enabled: Boolean(project) && !actionBusy, run: previewGeneration },
    { label: "Show generated statement (Alt+F12)", category: "Navigation", enabled: hasSource && !actionBusy, run: () => showGeneratedStatement(editorView) },
    { label: "Quick fix… (Ctrl/Cmd+.)", category: "Editor", enabled: hasSource && !actionBusy, run: () => quickFix(editorView) },
    { label: "Compare with saved source", category: "Editor", enabled: hasSource && !actionBusy, run: () => openComparison() },
    { label: "Format document (Shift+Alt+F)", category: "Editor", enabled: hasSource && !actionBusy, run: () => formatDocument(editorView) },
    { label: splitEnabled ? "Hide live split" : "Show live split", category: "Editor", enabled: hasSource, run: toggleSidePreview },
    { label: "Generate project files", category: "Build", enabled: Boolean(project?.plan_valid || dirtySource()) && !hasConflicts && !actionBusy, run: generateFiles },
    { label: autoGenerateEnabled ? "Disable Auto Generate" : "Enable Auto Generate", category: "Build", enabled: Boolean(project) && !actionBusy, run: () => {
      const control = $("#auto-generate");
      control.checked = !autoGenerateEnabled;
      control.dispatchEvent(new Event("change", { bubbles: true }));
    } },
    { label: "Rename symbol…", category: "Code", enabled: hasSource && !actionBusy, run: () => editorView && beginRename(editorView) },
    { label: "Find references", category: "Code", enabled: hasSource && !actionBusy, run: () => editorView && showReferences(editorView) },
    { label: "Toggle fold", category: "Editor", enabled: Boolean(active), run: () => toggleFold(editorView) },
    { label: "Fold all", category: "Editor", enabled: Boolean(active), run: () => foldAll(editorView) },
    { label: showMinimap ? "Hide minimap" : "Show minimap", category: "Editor", enabled: Boolean(active), run: toggleMinimap },
    { label: typeHintsEnabled ? "Hide type hints" : "Show type hints", category: "Editor", enabled: hasSource, run: toggleTypeHints },
    { label: "Unfold all", category: "Editor", enabled: Boolean(active), run: () => unfoldAll(editorView) },
    { label: "Linter extensions…", category: "Tools", enabled: Boolean(project) && !actionBusy, run: openLinters },
    { label: "Show Architecture", category: "Panels", enabled: Boolean(project), run: () => $(".dock-tab[data-panel='architecture']").click() },
    { label: "Show Tests", category: "Panels", enabled: Boolean(project), run: () => $(".dock-tab[data-panel='tests']").click() },
    { label: "Show Test History", category: "Panels", enabled: Boolean(project), run: openTestHistory },
    { label: "Show Problems", category: "Panels", enabled: true, run: () => document.querySelector('.dock-tab[data-panel="problems"]')?.click() },
    { label: "Show Git status", category: "Panels", enabled: true, run: () => document.querySelector('.dock-tab[data-panel="git"]')?.click() },
    { label: "Show local chat", category: "Panels", enabled: true, run: () => document.querySelector('.dock-tab[data-panel="chat"]').click() },
    { label: "Local model…", category: "Settings", enabled: !$("#chat-settings").disabled, run: chat.openSettings },
    { label: "Show Agent review", category: "Panels", enabled: true, run: () => document.querySelector('.dock-tab[data-panel="agent"]')?.click() },
    { label: "Review agent proposal", category: "Agent", enabled: Boolean(project) && !actionBusy, run: loadAgentProposal },
    { label: "Undo latest agent apply", category: "Agent", enabled: Boolean(latestUndoAuditRecord()) && !actionBusy, run: undoAgentProposal },
    { label: "Refresh Git status", category: "Git", enabled: Boolean(project) && !actionBusy, run: refreshGitStatus },
    { label: "Show Console", category: "Panels", enabled: true, run: () => document.querySelector('.dock-tab[data-panel="logs"]')?.click() },
    { label: "Switch to UC source", category: "Editor", enabled: Boolean(project?.files.length), run: () => document.querySelector('.language-tab[data-language="uc"]')?.click() },
    { label: "Switch to generated preview", category: "Editor", enabled: hasOutputs, run: () => document.querySelector('.language-tab[data-language="target"]')?.click() },
  ].filter((command) => command.enabled);
}

function openCommandPalette() {
  const dialog = $("#command-palette-dialog");
  if (dialog.open) return;
  $("#command-palette-query").value = "";
  commandPaletteIndex = 0;
  renderCommandPaletteResults(true);
  dialog.showModal();
  $("#command-palette-query").focus();
  $("#command-palette-query").select();
}

function renderCommandPaletteResults(resetIndex = false) {
  const results = $("#command-palette-results");
  results.replaceChildren();
  const query = $("#command-palette-query").value.trim().toLowerCase();
  commandPaletteMatches = availableCommands().filter(command => matchesCommand(command, query));
  if (resetIndex) commandPaletteIndex = 0;
  if (!commandPaletteMatches.length) {
    commandPaletteIndex = -1;
    const empty = document.createElement("div");
    empty.className = "quick-open-empty";
    setLabel(empty, "No matching commands.");
    results.append(empty);
    return;
  }
  commandPaletteIndex = Math.max(0, Math.min(commandPaletteIndex, commandPaletteMatches.length - 1));
  commandPaletteMatches.forEach((command, index) => {
    const option = document.createElement("button");
    option.className = "quick-open-option command-option";
    option.type = "button";
    option.setAttribute("role", "option");
    option.setAttribute("aria-selected", String(index === commandPaletteIndex));
    option.dataset.index = String(index);
    const category = document.createElement("span");
    category.className = "command-category";
    category.textContent = uiText(command.category);
    const label = document.createElement("span");
    label.className = "quick-open-path";
    label.textContent = uiText(command.label);
    option.append(category, label);
    option.addEventListener("click", () => runPaletteCommand(command));
    results.append(option);
  });
  results.querySelector("[aria-selected='true']")?.scrollIntoView?.({ block: "nearest" });
}

function moveCommandPaletteSelection(delta) {
  if (!commandPaletteMatches.length) return;
  const optionHadFocus = Boolean(document.activeElement?.closest?.(".command-option"));
  commandPaletteIndex = (commandPaletteIndex + delta + commandPaletteMatches.length) % commandPaletteMatches.length;
  const options = $("#command-palette-results").querySelectorAll(".command-option");
  options.forEach((option, index) => option.setAttribute("aria-selected", String(index === commandPaletteIndex)));
  options[commandPaletteIndex]?.scrollIntoView?.({ block: "nearest" });
  if (optionHadFocus) options[commandPaletteIndex]?.focus();
}

function runPaletteCommand(command) {
  $("#command-palette-dialog").close();
  try {
    const result = command.run();
    if (result && typeof result.catch === "function") result.catch((error) => showToast(String(error), "error"));
  } catch (error) {
    showToast(String(error), "error");
  }
}

async function chooseCreateLocation() {
  const selected = await open({ directory: true, multiple: false });
  if (typeof selected !== "string") return;
  pendingCreateLocation = selected;
  $("#create-location").textContent = selected;
}

async function createWorkspace(options, generation = generationChoice("manual")) {
  await flushWorkspaceSessionSave();
  const snapshot = await invoke("create_project", options);
  recent.remember(snapshot);
  resetOpenDocuments();
  collapsedTreeFolders.clear();
  renderProject(snapshot, generation);
  persistAutoGeneratePreferences();
  const first = options.migrationId ? (options.includeFunctions ? "src/imported.uc" : "src/models.uc") : snapshot.files[0];
  if (first) await openSource(first);
  return snapshot;
}

$("#native-import").onclick = () => {
  $("#create-dialog").close();
  importWizard({invoke, open, create:async options => {
    if (actionBusy || !(await prepareWorkspaceTransition("Importing Python declarations"))) return false;
    setBusy(true, "Creating project…");
    try {
      const snapshot = await createWorkspace(options);
      showToast("Imported UC draft into "+snapshot.name, "success");
      return true;
    } finally { setBusy(false); }
  }});
};

async function submitCreateProject(event) {
  event.preventDefault();
  if (event.submitter?.value === "cancel") {
    $("#create-dialog").close();
    return;
  }
  const submitButton = $("#create-submit");
  if (submitButton.disabled) return;
  const name = $("#new-name").value;
  const framework = $("#new-framework").value || null;
  const target = $("#new-target").value;
  const splitMode = $("#new-split-mode").value;
  const generation = generationChoice($("#new-generation").value);
  const initializeGit = $("#new-git").checked;
  const sourceRootEnabled = $("#new-source-root-enabled").checked;
  const sourceRoot = sourceRootEnabled ? $("#new-source-root").value.trim() : null;
  const additionalTargets = [...document.querySelectorAll("[data-additional-target]:checked")]
    .map((input) => input.value)
    .filter((name) => name !== target);
  if (!pendingCreateLocation) {
    showToast("Choose where to create the project.", "warning");
    return;
  }
  if (sourceRootEnabled && !sourceRoot) {
    showToast("Enter a project-relative UC source folder.", "warning");
    $("#new-source-root").focus();
    return;
  }
  submitButton.disabled = true;
  let canCreate = false;
  try {
    canCreate = await prepareWorkspaceTransition("Creating a new project");
  } finally {
    submitButton.disabled = false;
  }
  if (!canCreate) return;
  const parent = pendingCreateLocation;
  if (!parent) return;
  $("#create-dialog").close();
  setBusy(true, "Creating project…");
  try {
    const snapshot = await createWorkspace({parent, name, target, additionalTargets, splitMode, sourceRoot, framework}, generation);
    if (initializeGit && project?.root === snapshot.root) {
      try {
        await initializeLocalGit(snapshot.root);
      } catch (error) {
        if (project?.root !== snapshot.root) return;
        gitStatusError = redactLogSecrets(String(error));
        appendLog("Git initialization failed: " + gitStatusError, { channel: "git", severity: "warning" });
        showToast(`Created ${snapshot.name}. Git initialization failed: ${gitStatusError}`, "warning");
        return;
      } finally {
        renderGitStatus();
      }
    }
    showToast(framework?.endsWith("-catalog") ? `Created ${snapshot.name}. See CATALOG.md for setup.` : `Created ${snapshot.name}`, "success");
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
}

function openNewSourceDialog() {
  if (!project?.source_root) {
    showToast("New source files require a recursive project source root.", "warning");
    return;
  }
  $("#new-source-path").value = `${project.source_root}/new-source.uc`;
  $("#new-source-dialog").showModal();
  $("#new-source-path").focus();
  $("#new-source-path").select();
}

async function submitNewSource(event) {
  event.preventDefault();
  if (event.submitter?.value === "cancel") {
    $("#new-source-dialog").close();
    return;
  }
  if (!project?.source_root) return;
  const relativePath = $("#new-source-path").value;
  if (!relativePath) {
    showToast("Enter a project-relative .uc path.", "warning");
    return;
  }
  if (!(await saveDirtyDocuments())) return;
  setBusy(true, "Creating UC source file…");
  try {
    const snapshot = await invoke("create_source_file", { relativePath });
    $("#new-source-dialog").close();
    renderProject(snapshot);
    await openSource(relativePath);
    showToast(`Created ${relativePath}`, "success");
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
}

async function openFileRenameDialog() {
  if (actionBusy) return;
  const active = documents.get(activeKey);
  if ((!project?.source_root && project?.sources?.length !== 1) || active?.kind !== "source" || !project.sources.includes(active.path)) {
    showToast("Select an included UC source in a supported project first.", "info");
    return;
  }
  const sourcePath = active.path;
  if (!(await saveDirtyDocuments())) return;
  if (documents.get(activeKey)?.path !== sourcePath) return;
  pendingFileRename = sourcePath;
  $("#file-rename-path").value = sourcePath;
  $("#file-rename-note").textContent = project.source_root
    ? "The destination must stay inside the source root, and its folder must already exist. UC import paths update automatically."
    : "The destination must stay inside the project, and its folder must already exist. UC Studio updates the source path in uc.project.";
  $("#file-rename-dialog").showModal();
  $("#file-rename-path").focus();
  $("#file-rename-path").select();
}

async function submitFileRename(event) {
  event.preventDefault();
  if (event.submitter?.value === "cancel") {
    $("#file-rename-dialog").close();
    return;
  }
  const fromPath = pendingFileRename;
  const toPath = $("#file-rename-path").value;
  if (!fromPath || !toPath) {
    showToast("Enter a project-relative .uc destination path.", "warning");
    return;
  }
  if (fromPath === toPath) {
    $("#file-rename-dialog").close();
    pendingFileRename = null;
    return;
  }
  setBusy(true, "Renaming UC source and updating imports…");
  try {
    const result = await invoke("rename_source_file", { fromPath, toPath });
    const snapshot = result.project;
    const availableOutputs = new Map(snapshot.outputs.map((output) => [output.path, output]));
    const openFiles = [...documents.values()]
      .map((entry) => ({
        kind: entry.kind,
        path: entry.kind === "source" && entry.path === fromPath ? toPath : entry.path,
      }))
      .filter((entry) => entry.kind === "source"
        ? snapshot.files.includes(entry.path)
        : availableOutputs.has(entry.path))
      .slice(-128);
    const active = documents.get(activeKey);
    const activeFile = active
      ? { kind: active.kind, path: active.kind === "source" && active.path === fromPath ? toPath : active.path }
      : null;

    resetOpenDocuments();
    renderProject(snapshot);
    restoringOpenFiles = true;
    try {
      for (const file of openFiles) {
        if (file.kind === "source") await openSource(file.path);
        else openOutput(availableOutputs.get(file.path));
      }
      if (activeFile && openFiles.some((file) => file.kind === activeFile.kind && file.path === activeFile.path)) {
        if (activeFile.kind === "source") await openSource(activeFile.path);
        else openOutput(availableOutputs.get(activeFile.path));
      } else if (!openFiles.length && snapshot.files.length) {
        await openSource(snapshot.files[0]);
      }
    } finally {
      restoringOpenFiles = false;
    }
    scheduleWorkspaceSessionSave();
    $("#file-rename-dialog").close();
    pendingFileRename = null;
    for (const warning of result.warnings || []) appendLog(warning);
    const updatedCount = Array.isArray(result.updated_sources) ? result.updated_sources.length : 0;
    const importMessage = updatedCount ? `; imports updated in ${updatedCount} source file${updatedCount === 1 ? "" : "s"}` : "";
    const outputNeedsRegeneration = snapshot.outputs.some((output) => ["new", "new-parent", "stale"].includes(output.status));
    const outputHasConflicts = hasOutputConflicts(snapshot);
    const outputMessage = outputHasConflicts
      ? " Review output conflicts before generating."
      : outputNeedsRegeneration ? " Generated outputs need regeneration." : " Generation plan refreshed.";
    showToast(`Renamed ${fromPath} to ${toPath}${importMessage}.${outputMessage}`, "success");
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
}

async function openFileDeleteDialog() {
  if (actionBusy) return;
  const active = documents.get(activeKey);
  if (!project?.source_root || active?.kind !== "source" || !project.sources.includes(active.path)) {
    showToast("Select an included UC source in a recursive-source-root project first.", "info");
    return;
  }
  const sourcePath = active.path;
  if (!(await saveDirtyDocuments())) return;
  const current = documents.get(activeKey);
  if (current?.kind !== "source" || current.path !== sourcePath) return;
  pendingFileDelete = sourcePath;
  $("#delete-source-relative").textContent = sourcePath;
  $("#delete-source-absolute").textContent = absoluteSourcePath(sourcePath);
  $("#delete-source-dialog").showModal();
  $("#delete-source-cancel").focus();
}

async function submitFileDelete(event) {
  event.preventDefault();
  if (event.submitter?.value === "cancel") {
    $("#delete-source-dialog").close();
    return;
  }
  if (actionBusy) return;
  const sourcePath = pendingFileDelete;
  if (!sourcePath) return;
  setBusy(true, `Deleting ${sourcePath}…`);
  try {
    const result = await invoke("delete_source_file", { relativePath: sourcePath });
    const snapshot = result.project;
    const availableOutputs = new Map(snapshot.outputs.map((output) => [output.path, output]));
    const previousDocuments = [...documents.values()];
    const previousActiveIndex = [...documents.keys()].indexOf(activeKey);
    const previousActive = documents.get(activeKey);
    const openFiles = previousDocuments
      .filter((entry) => !(entry.kind === "source" && entry.path === sourcePath))
      .map((entry) => ({ kind: entry.kind, path: entry.path }))
      .filter((entry) => entry.kind === "source"
        ? snapshot.files.includes(entry.path)
        : availableOutputs.has(entry.path))
      .slice(-128);
    const activeFile = previousActive?.kind === "source" && previousActive.path === sourcePath
      ? openFiles[Math.min(previousActiveIndex, openFiles.length - 1)] || null
      : previousActive
        ? { kind: previousActive.kind, path: previousActive.path }
        : null;

    resetOpenDocuments();
    renderProject(snapshot);
    restoringOpenFiles = true;
    try {
      for (const file of openFiles) {
        if (file.kind === "source") await openSource(file.path);
        else openOutput(availableOutputs.get(file.path));
      }
      if (activeFile && openFiles.some((file) => file.kind === activeFile.kind && file.path === activeFile.path)) {
        if (activeFile.kind === "source") await openSource(activeFile.path);
        else openOutput(availableOutputs.get(activeFile.path));
      } else if (!openFiles.length && snapshot.files.length) {
        await openSource(snapshot.files[0]);
      }
    } finally {
      restoringOpenFiles = false;
    }
    scheduleWorkspaceSessionSave();
    $("#delete-source-dialog").close();
    pendingFileDelete = null;
    for (const warning of result.warnings || []) appendLog(warning);
    showToast(`Deleted ${sourcePath}. Review the refreshed generation plan before generating files.`, "success");
  } catch (error) {
    showToast(String(error), "error");
  } finally {
    setBusy(false);
  }
}

function resetOpenDocuments() {
  chat.clear();
  sidePreview.reset();
  $("#preview-warning").hidden = true;
  previewError = null;
  liveOutputs = null;
  previewState = "";
  validationTimer.cancel();
  window.clearTimeout(autoGenerationTimer);
  window.clearTimeout(workspaceSessionTimer);
  projectSearchSequence += 1;
  projectSearchMatches = [];
  projectSearchLastQuery = "";
  workspaceSessionTimer = null;
  validationSequence += 1;
  autoGenerationSequence += 1;
  autoGenerationPending = false;
  autoGenerationDeadline = 0;
  autoGenerationTimer = null;
  liveDiagnostics = null;
  closedTabs.clear();
  documents.clear();
  activeKey = null;
  navigation.reset();
  if (editorView) editorView.destroy();
  editorView = null;
  renderFileTabs();
  setLabel($("#active-path"), "Welcome");
  setLabel($("#dirty-indicator"), "");
  editorHost.innerHTML = '<div class="welcome-screen"><div class="welcome-kicker">ONE LANGUAGE. EVERY TARGET.</div><h1>Build with UC.</h1><p>Open a local UC project to edit source, inspect diagnostics, and preview generated files.</p><button id="welcome-open" class="button button-primary">Open project</button><button id="welcome-setup" class="button button-quiet">Set up Studio…</button></div>';
  bindTemplate(editorHost);
  $("#welcome-open").addEventListener("click", chooseProject);
}

const recent = recentProjects();
const showRecent = recentDialog($("#recent-dialog"), recent, () => project?.root, loadProject, chooseProject);
$("#recent-projects").addEventListener("click", showRecent);
$("#open-project").addEventListener("click", chooseProject);
$("#welcome-open").addEventListener("click", chooseProject);
root.addEventListener("click", event => { if (event.target.id === "welcome-setup") openSetup(); });
$("#new-project").addEventListener("click", () => openCreateDialog());
$("#new-source-root-enabled").addEventListener("change", (event) => {
  $("#new-source-root").disabled = !event.currentTarget.checked;
  if (event.currentTarget.checked) $("#new-source-root").focus();
});
async function openNativeOrigin(origin, staleMessage = "Source changed. Validate generated code again.") {
  const stale = () => showToast(staleMessage, "warning");
  if (!project || project.root !== origin.root || !project.sources.includes(origin.path)) return stale();
  if (editorTarget !== origin.target && project.targets.includes(origin.target)) switchEditorTarget(origin.target);
  if (activeKey !== "source:" + origin.path && !(await openSource(origin.path))) return;
  if (project?.root !== origin.root || !editorView) return stale();
  const anchor = nativeOffset(editorView.state, documents.get(activeKey), origin);
  if (anchor === null) return stale();
  editorView.dispatch({ selection: { anchor }, effects: EditorView.scrollIntoView(anchor, { y: "center" }) });
  editorView.focus();
}

const openToolchains = toolchainDialog($("#tool-dialog"), invoke, () => ({
  root: project?.root,
  sources: () => otherSources(documents, null, true),
  targets: project?.targets?.length ? project.targets : project ? [project.target] : [],
  active: editorTarget,
}), openNativeOrigin);
const direct = directRunner(invoke, includeEdits => {
  if (!project || actionBusy || windowClose.pending) return null;
  return {workspace:project.root,target:editorTarget || project.target,
    overrides:includeEdits ? otherSources(documents,null,true) : {}};
}, openNativeOrigin, openDebugger);
$("#run-uc").onclick = direct.open;
const chat = localChat(invoke, () => {
  const entry = documents.get(activeKey);
  if (entry?.kind !== "source" || !editorView) throw Error(uiText("Select UC text first."));
  const { from, to } = editorView.state.selection.main;
  if (to - from > 65536) throw Error(uiText("Request exceeds 64 KiB. Reduce the selection or omit history."));
  return { text:editorView.state.sliceDoc(from, to), snapshot:() => captureEdit({root:project?.root,entry,view:editorView}) };
}, async (snapshot, answer, active) => {
  const { compare } = await import("./compare.js");
  return reviewEdit(snapshot, answer, {
    active,
    current: () => {
      const entry = documents.get(activeKey);
      return {
        root:project?.root, entry, view:editorView, auto:autoGenerateEnabled,
        blocked:actionBusy || windowClose.pending || diskConflict() || autoGenerationInFlight ||
          Boolean(document.querySelector("dialog[open]")),
        overrides:() => otherSources(documents, entry, true),
      };
    },
    validate:args => invoke("validate_source",args),
    compare:({path,before,after,left,right,label}) => new Promise(resolve =>
      compare($("#compare-dialog"),{path,before,after,diskReview:{left,right,label,resolve}})),
  });
}, () => project && ({
  root:project.root, sources:project.sources, project, target:editorTarget || project.target,
  dirty:() => otherSources(documents, null, true),
  open:path => documents.get("source:"+path)?.kind === "source",
  buffer:path => documents.get("source:"+path)?.text,
}));
const setupDefaults = projectDefaults(() => localStorage, message => showToast(message, "warning"));
const openSetup = firstRun({
  dialog: $("#setup"), language: $("#ui-language"), defaults: setupDefaults,
  inventory: () => invoke("find_toolchains"),
  browse: () => import.meta.env.UC_PREVIEW_FIXTURE || open({ directory:true, multiple:false }),
  appearance: openAppearance, example: () => openCreateDialog(true),
});
function beginFirstRun() {
  if (!project && !actionBusy && !windowClose.pending && !setupDefaults.read().done &&
      !document.querySelector("dialog[open]")) openSetup();
}
const showPane = setupPanes();
$("#appearance-button").onclick = openAppearance;
$("#toolchains").onclick = openToolchains;
$("#command-palette").addEventListener("click", openCommandPalette);
$("#quick-open").addEventListener("click", openQuickOpen);
$("#new-source").addEventListener("click", openNewSourceDialog);
$("#save-file").addEventListener("click", saveActiveDocument);
$("#source-history").addEventListener("click", () => { void openSourceHistory(); });
$("#rename-symbol").addEventListener("click", () => editorView && beginRename(editorView));
$("#find-references").addEventListener("click", () => editorView && showReferences(editorView));
$("#preview-project").addEventListener("click", previewGeneration);
$("#build-project").addEventListener("click", generateFiles);
$("#auto-generate").addEventListener("change", (event) => {
  autoGenerateEnabled = event.target.checked;
  persistAutoGeneratePreferences();
  updateActions();
  if (!autoGenerateEnabled) {
    cancelPendingAutoGeneration();
    setAutoGenerateStatus("Auto Generate is off");
    return;
  }
  const active = documents.get(activeKey);
  const dirtySource = [...documents.values()].find((entry) => entry.kind === "source" && entry.dirty);
  const validationDocument = active?.kind === "source" ? active : dirtySource;
  if (dirtySource && validationDocument) {
    beginAutoGenerationDebounce();
    scheduleLiveValidation(validationDocument, 400);
  } else {
    setAutoGenerateStatus(`Auto Generate is ready · ${autoGenerateDebounceMs / 1000} s delay`);
  }
});
$("#auto-generate-debounce").addEventListener("change", (event) => {
  const debounceMs = Number(event.target.value);
  if (!generationDelays.includes(debounceMs)) return;
  autoGenerateDebounceMs = debounceMs;
  persistAutoGeneratePreferences();
  const active = documents.get(activeKey);
  const dirtySource = [...documents.values()].find((entry) => entry.kind === "source" && entry.dirty);
  const validationDocument = active?.kind === "source" ? active : dirtySource;
  if (autoGenerateEnabled && dirtySource && validationDocument) {
    beginAutoGenerationDebounce();
    scheduleLiveValidation(validationDocument, 400);
  }
});
$("#choose-location").addEventListener("click", chooseCreateLocation);
$("#create-form").addEventListener("submit", submitCreateProject);
$("#create-dismiss").addEventListener("click", () => $("#create-dialog").close());
$("#create-cancel").addEventListener("click", () => $("#create-dialog").close());
$("#create-dialog").addEventListener("close", () => {
  $("#new-framework").value = "";
  refreshCreateTargetChoices();
  pendingCreateLocation = null;
  setLabel($("#create-location"), "Choose a parent folder");
});
$("#new-source-form").addEventListener("submit", submitNewSource);
$("#new-source-dismiss").addEventListener("click", () => $("#new-source-dialog").close());
$("#new-source-cancel").addEventListener("click", () => $("#new-source-dialog").close());
$("#rename-file").addEventListener("click", openFileRenameDialog);
$("#file-rename-form").addEventListener("submit", submitFileRename);
$("#file-rename-dialog").addEventListener("close", () => { pendingFileRename = null; });
$("#file-rename-dismiss").addEventListener("click", () => $("#file-rename-dialog").close());
$("#file-rename-cancel").addEventListener("click", () => $("#file-rename-dialog").close());
$("#delete-file").addEventListener("click", openFileDeleteDialog);
$("#delete-source-form").addEventListener("submit", submitFileDelete);
$("#delete-source-dialog").addEventListener("close", () => { pendingFileDelete = null; });
$("#delete-source-dismiss").addEventListener("click", () => $("#delete-source-dialog").close());
$("#delete-source-cancel").addEventListener("click", () => $("#delete-source-dialog").close());
$("#rename-form").addEventListener("submit", submitRename);
$("#rename-dismiss").addEventListener("click", () => $("#rename-dialog").close());
$("#rename-cancel").addEventListener("click", () => $("#rename-dialog").close());
$("#close-tab-save").addEventListener("click", saveAndClosePendingTab);
$("#close-tab-discard").addEventListener("click", discardAndClosePendingTab);
$("#close-tab-cancel").addEventListener("click", () => $("#close-tab-dialog").close());
$("#close-tab-dismiss").addEventListener("click", () => $("#close-tab-dialog").close());
$("#close-tab-dialog").addEventListener("close", () => { pendingCloseKey = null; });
$("#unsaved-workspace-save").addEventListener("click", () => settleWorkspaceTransition("save"));
$("#unsaved-workspace-discard").addEventListener("click", () => settleWorkspaceTransition("discard"));
$("#unsaved-workspace-cancel").addEventListener("click", () => settleWorkspaceTransition("cancel"));
$("#unsaved-workspace-dismiss").addEventListener("click", () => settleWorkspaceTransition("cancel"));
$("#unsaved-workspace-dialog").addEventListener("close", (event) => {
  // A queued close event can arrive after a second request reopened the dialog.
  if (event.currentTarget.open) return;
  const resolve = pendingWorkspaceDecision;
  pendingWorkspaceDecision = null;
  resolve?.("cancel");
});
$("#recovery-dialog").addEventListener("cancel", (event) => event.preventDefault());
$("#recovery-dialog").addEventListener("close", event => {
  if (event.currentTarget.open) return;
  $("#draft-preview").hidden = true;
  $("#draft-text").value = "";
  $("#draft-copy").onclick = null;
  $("#draft-save").onclick = null;
  $("#recovery-files").replaceChildren();
});
$("#recovery-restore").addEventListener("click", () => void restoreRecoverySnapshot());
$("#recovery-discard").addEventListener("click", () => void discardRecoverySnapshot());
$("#quick-open-query").addEventListener("input", () => renderQuickOpenResults(true));
$("#find-in-files").addEventListener("click", openFindInFiles);
$("#find-in-editor").addEventListener("click", () => editorView && openSearchPanel(editorView));
$("#project-search-submit").addEventListener("click", searchProjectSources);
$("#project-search-form").addEventListener("input", () => {
  $("#project-search-help").hidden = !$("#project-search-regex").checked;
  projectSearchSequence += 1;
  projectSearchMatches = [];
  projectSearchLastQuery = "";
  $("#project-search-submit").disabled = false;
  setLabel($("#project-search-summary"), "Press Enter or choose Search to search included UC source files.");
  renderProjectSearchResults();
});
$("#command-palette-query").addEventListener("input", () => renderCommandPaletteResults(true));
$("#quick-open-dialog").addEventListener("keydown", (event) => {
  if (event.target !== $("#quick-open-query") && !event.target?.closest?.(".quick-open-option")) return;
  if (event.key === "ArrowDown") {
    event.preventDefault();
    moveQuickOpenSelection(1);
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    moveQuickOpenSelection(-1);
  } else if (event.key === "Enter") {
    event.preventDefault();
    const option = event.target?.closest?.(".quick-open-option");
    const index = option ? Number(option.dataset.index) : quickOpenIndex;
    if (quickOpenMatches[index]) openQuickOpenEntry(quickOpenMatches[index]);
  }
});
$("#command-palette-dialog").addEventListener("keydown", (event) => {
  if (event.target !== $("#command-palette-query") && !event.target?.closest?.(".command-option")) return;
  if (event.key === "ArrowDown") {
    event.preventDefault();
    moveCommandPaletteSelection(1);
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    moveCommandPaletteSelection(-1);
  } else if (event.key === "Enter") {
    event.preventDefault();
    const option = event.target?.closest?.(".command-option");
    const index = option ? Number(option.dataset.index) : commandPaletteIndex;
    if (commandPaletteMatches[index]) runPaletteCommand(commandPaletteMatches[index]);
  }
});
$("#project-search-form").addEventListener("submit", (event) => event.preventDefault());
$("#project-search-dialog").addEventListener("keydown", (event) => {
  if (!event.target?.matches?.("#project-search-query, .project-search-options input") && !event.target?.closest?.(".project-search-option")) return;
  if (event.key === "ArrowDown") {
    event.preventDefault();
    moveProjectSearchSelection(1);
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    moveProjectSearchSelection(-1);
  } else if (event.key === "Enter") {
    event.preventDefault();
    const option = event.target?.closest?.(".project-search-option");
    if (option) {
      const match = projectSearchMatches[Number(option.dataset.index)];
      if (match) openProjectSearchMatch(match);
    } else if (projectSearchLastQuery === $("#project-search-query").value && projectSearchMatches.length) {
      openProjectSearchMatch(projectSearchMatches[projectSearchIndex]);
    } else {
      searchProjectSources();
    }
  }
});
window.addEventListener("keydown", (event) => {
  if (event.key === "F8" && !event.defaultPrevented && !event.isComposing && !event.altKey &&
      !event.ctrlKey && !event.metaKey && project && !document.querySelector("dialog[open]")) {
    event.preventDefault();
    stepProblem(event.shiftKey);
    return;
  }
  if (event.defaultPrevented || event.isComposing || event.altKey || !(event.ctrlKey || event.metaKey)) return;
  const key = event.key.toLowerCase();
  if (key === "q" && !event.shiftKey) {
    event.preventDefault();
    if (!event.repeat && !document.querySelector("dialog[open]:not(#tool-dialog):not(#debug-dialog)")) void windowClose.request();
    return;
  }
  if (key === "t" && event.shiftKey) {
    event.preventDefault();
    if (!event.repeat) void reopenClosedTab();
    return;
  }
  if (key === "f" && event.shiftKey) {
    event.preventDefault();
    if (document.querySelector("dialog[open]")) return;
    if (project) openFindInFiles();
    else showToast("Open a project to search its source files.", "info");
    return;
  }
  if (key !== "p") return;
  if (document.querySelector("dialog[open]")) {
    event.preventDefault();
    return;
  }
  event.preventDefault();
  if (event.shiftKey) openCommandPalette();
  else if (project) openQuickOpen();
  else showToast("Open a project to search its files.", "info");
});
$("#rename-dialog").addEventListener("close", () => {
  if (!$("#rename-dialog").returnValue || $("#rename-dialog").returnValue === "cancel") pendingRename = null;
});

const windowClose = createWindowCloseHandler({
  busy: () => actionBusy,
  notifyQueued: () => showToast("UC Studio will close when the current operation finishes.", "info"),
  hideRecovery() {
    void direct.close();
    void stopTest();
    void closeDebugger()?.catch(() => {});
    if ($("#tool-dialog").open) void openToolchains.stop();
    const dialog = $("#recovery-dialog");
    if (!dialog.open) return false;
    dialog.close();
    return true;
  },
  restoreRecovery: () => project && offerRecoveryForWorkspace(project.root),
  ask: () => askWorkspaceTransition("Closing UC Studio"),
  save: saveDirtyDocuments,
  lock() {
    // The save/discard decision is final. Invalidate queued and in-flight
    // previews before flushing the session, without waiting for compilation.
    validationTimer.cancel();
    validationSequence++;
    window.clearTimeout(autoGenerationTimer);
    autoGenerationTimer = null;
    setBusy(true, "Closing UC Studio…");
  },
  flushSession: flushWorkspaceSessionSave,
  clearRecovery: clearRecoverySnapshotForCurrentWorkspace,
  confirmKeepRecovery(error, choice) {
    appendLog("Could not update recovery data on exit. " + String(error), {channel:"recovery", severity:"warning"});
    const dialog = $("#quit-recovery-dialog");
    const note = choice === "discard" ? "Your discarded edits may still be offered on restart."
      : "Previous drafts may still be offered on restart.";
    $("#quit-recovery-note").textContent = note + " Stay to check the Console and try again, or quit with the existing recovery data.";
    dialog.returnValue = "stay";
    dialog.showModal();
    return new Promise(resolve => dialog.addEventListener("close", () => resolve(dialog.returnValue === "quit"), {once:true}));
  },
  async destroy() {
    await Promise.all([openToolchains.stop(), stopTest(), closeDebugger(), direct.close()]);
    await getCurrentWindow().destroy();
  },
  resume(preserveRecovery) {
    setBusy(false);
    const source = dirtySource() ?? documents.get(activeKey);
    if (source?.kind === "source") scheduleLiveValidation(source, 0);
    scheduleWorkspaceSessionSave();
    if (!preserveRecovery) scheduleRecoverySnapshot();
  },
  report: (error) => showToast(`Could not close UC Studio: ${String(error)}`, "error"),
});

try {
  await getCurrentWindow().onCloseRequested((event) => {
    event.preventDefault();
    void windowClose.request();
  });
} catch (error) {
  showToast(`Could not protect the Studio close action: ${String(error)}`, "error");
}
const pollOutputs = outputPoller(
  () => actionBusy || autoGenerationInFlight || windowClose.pending || document.querySelector("dialog[open]") ? null : project,
  args => invoke("poll_output_changes", args),
  notice => {
    project.diskNotice = notice;
    if (hasOutputConflicts(project)) {
      cancelPendingAutoGeneration();
      if (autoGenerateEnabled) setAutoGenerateStatus("Auto Generate paused · resolve output conflicts");
    }
    const scroll = $("#generation-plan").scrollTop;
    renderPlan();
    $("#generation-plan").scrollTop = scroll;
    updateActions();
  },
);
window.setInterval(pollOutputs, 1500);
window.addEventListener("focus", pollOutputs);
const checkSources = sourcePoller(
  () => actionBusy || autoGenerationInFlight || windowClose.pending || document.querySelector("dialog[open]") ? null : project,
  documents,
  (workspace, paths) => invoke("source_revisions", {workspace, paths}),
  path => invoke("read_source", {relativePath:path}),
  changed => {
    if (diskConflict()) {
      cancelPendingAutoGeneration();
      if (autoGenerateEnabled) setAutoGenerateStatus("Auto Generate paused · review source changes on disk");
    }
    invalidateAgentPreviewForSavedPaths(changed.map(entry => entry.path));
    scheduleRecoverySnapshot();
    renderFileTabs();
    updateActions();
  },
);
const pollSources = () => checkSources().catch(() => { /* Retry after workspace transitions. */ });
window.setInterval(pollSources, 1500);
window.addEventListener("focus", pollSources);
$("#review-disk").addEventListener("click", reviewDiskChange);
$("#save-copy").addEventListener("click", async () => {
  const entry = documents.get(activeKey);
  if (actionBusy || entry?.diskStatus !== "unavailable") return;
  setBusy(true, "Saving a new copy…");
  try {
    if (await invoke("save_source_copy", {contents:entry.text})) {
      showToast("Copy saved. The original tab remains open.", "info");
    }
  } catch (error) { showToast(String(error), "warning"); }
  finally { setBusy(false); }
});
updateActions();
for (const tab of document.querySelectorAll(".language-tab")) {
  tab.addEventListener("click", () => {
    if (tab.dataset.language === "uc") {
      returnToSource();
    } else if (displayedOutputs().length) {
      const outputs = displayedOutputs();
      openOutput(preferredFile(targetFiles(outputs, editorTarget), undefined, currentSourceLocation()) || outputs[0]);
    } else {
      showToast("Run a generation preview to see target files.", "info");
    }
  });
}
$("#workspace-target").addEventListener("change", (event) => switchEditorTarget(event.target.value));
$("#new-target").addEventListener("change", refreshCreateTargetChoices);
$("#new-framework").addEventListener("change", refreshCreateTargetChoices);
for (const tab of document.querySelectorAll(".dock-tab")) {
  tab.addEventListener("click", () => {
    showPane("tools");
    const activePanel = tab.dataset.panel;
    document.querySelectorAll(".dock-tab").forEach((item) => item.classList.toggle("active", item === tab));
    $("#logs-panel").classList.toggle("hidden", activePanel !== "logs");
    $("#architecture-panel").classList.toggle("hidden", activePanel !== "architecture");
    $("#tests-panel").classList.toggle("hidden", activePanel !== "tests");
    refreshGraph();
    $("#git-panel").classList.toggle("hidden", activePanel !== "git");
    $("#problems-panel").classList.toggle("hidden", activePanel !== "problems");
    $("#references-panel").classList.toggle("hidden", activePanel !== "references");
    $("#chat-panel").classList.toggle("hidden", activePanel !== "chat");
    $("#agent-panel").classList.toggle("hidden", activePanel !== "agent");
    if (activePanel === "logs") renderLogs();
    if (activePanel === "git") renderGitStatus();
    if (activePanel === "agent") {
      renderAgentReview();
      void refreshAgentAudit();
    }
  });
}
$("#git-refresh").addEventListener("click", () => { void refreshGitStatus(); });
$("#git-init").addEventListener("click", () => { void initializeGitRepository(); });
$("#git-branches").addEventListener("click", () => { void openGitBranches(); });
$("#git-tags").addEventListener("click", () => { void openGitTags(); });
$("#git-tags-refresh").addEventListener("click", () => { void refreshGitTags(); });
$("#git-tags-close").addEventListener("click", () => $("#git-tags-dialog").close());
$("#git-tags-dialog").addEventListener("cancel", (event) => {
  if (actionBusy) event.preventDefault();
});
$("#git-tag-create-form").addEventListener("submit", (event) => { void createGitTag(event); });
$("#git-stashes").addEventListener("click", () => { void openGitStashes(); });
$("#git-stashes-refresh").addEventListener("click", () => { void refreshGitStashes(); });
$("#git-stashes-close").addEventListener("click", () => $("#git-stashes-dialog").close());
$("#git-stashes-dialog").addEventListener("cancel", (event) => {
  if (actionBusy) event.preventDefault();
});
$("#git-stash-create-form").addEventListener("submit", (event) => { void createGitStash(event); });
$("#git-stash-drop-form").addEventListener("submit", (event) => { void dropGitStash(event); });
$("#git-stash-drop-close").addEventListener("click", () => $("#git-stash-drop-dialog").close());
$("#git-stash-drop-cancel").addEventListener("click", () => $("#git-stash-drop-dialog").close());
$("#git-stash-drop-dialog").addEventListener("cancel", (event) => {
  if (actionBusy) event.preventDefault();
});
$("#git-stash-drop-dialog").addEventListener("close", () => {
  pendingGitStashDrop = null;
  updateActions();
});
$("#git-branch-delete-form").addEventListener("submit", (event) => { void deleteGitBranch(event); });
$("#git-branch-delete-close").addEventListener("click", () => $("#git-branch-delete-dialog").close());
$("#git-branch-delete-cancel").addEventListener("click", () => $("#git-branch-delete-dialog").close());
$("#git-branch-delete-dialog").addEventListener("cancel", (event) => {
  if (actionBusy) event.preventDefault();
});
$("#git-branch-delete-dialog").addEventListener("close", () => {
  pendingGitBranchDelete = null;
  updateActions();
});
$("#git-branch-create-form").addEventListener("submit", (event) => {
  event.preventDefault();
  void runGitBranchOperation("git_create_and_switch_branch", $("#git-branch-name").value);
});
$("#git-branches-close").addEventListener("click", () => $("#git-branches-dialog").close());
$("#git-branches-dialog").addEventListener("cancel", (event) => {
  if (actionBusy) event.preventDefault();
});
$("#git-commit").addEventListener("click", openGitCommitDialog);
$("#git-commit-form").addEventListener("submit", (event) => { void commitGitChanges(event); });
$("#git-commit-cancel").addEventListener("click", () => $("#git-commit-dialog").close());
$("#git-commit-close").addEventListener("click", () => $("#git-commit-dialog").close());
$("#git-commit-dialog").addEventListener("close", () => {
  gitCommitReview = null;
  $("#git-commit-message").value = "";
  $("#git-commit-error").textContent = "";
  $("#git-commit-error").classList.add("hidden");
});
$("#git-commit-dialog").addEventListener("cancel", (event) => {
  if (actionBusy) event.preventDefault();
});
$("#git-diff-close").addEventListener("click", () => $("#git-diff-dialog").close());
$("#git-blame-close").addEventListener("click", () => $("#git-blame-dialog").close());
$("#git-history").addEventListener("click", () => { void openGitHistory(); });
$("#git-history-close").addEventListener("click", () => $("#git-history-dialog").close());
$("#agent-open-proposal").addEventListener("click", () => { void loadAgentProposal(); });
$("#agent-refresh-audit").addEventListener("click", () => { void refreshAgentAudit(); });
$("#agent-apply").addEventListener("click", () => { void applyAgentProposal(); });
$("#agent-undo").addEventListener("click", () => { void undoAgentProposal(); });
for (const selector of ["#log-severity", "#log-channel", "#log-grouping"]) {
  $(selector).addEventListener("change", renderLogs);
}
$("#log-search").addEventListener("input", renderLogs);
$("#log-auto-scroll").addEventListener("change", (event) => { logAutoScroll = event.target.checked; });
$("#log-copy").addEventListener("click", () => void copyVisibleLogs());
$("#log-export").addEventListener("click", exportVisibleLogs);
$("#log-clear").addEventListener("click", () => {
  logEntries.length = 0;
  renderLogs();
});

try {
  restoreLogHistory(await invoke("read_studio_logs"));
} catch (error) {
  showToast(`Could not restore stored console history: ${String(error)}`, "warning");
}

try {
  if (import.meta.env.UC_PREVIEW_FIXTURE) {
    const path = import.meta.env.UC_PREVIEW_FIXTURE;
    const id = path.split(/[\\/]/).pop();
    try {
      const { checkDesktop, checkSetup } = await import("../benchmarks/preview.js");
      if (import.meta.env.UC_PREVIEW_CATALOG && !localStorage.getItem(id))
        await checkSetup(beginFirstRun, openSetup, path, () => editorView);
      await loadProject(path);
      await checkDesktop(id, () => editorView, () => logEntries.findLast(entry => entry.channel === "build"),
        async stage => {
          appendLog(id + " READY " + stage);
          await logPersistenceChain;
        }, openNativeOrigin, () => { pendingCreateLocation = path; });
    } catch (error) {
      appendLog(id + " FAIL " + String(error));
      await logPersistenceChain;
      await getCurrentWindow().destroy();
    }
  } else if (import.meta.env.UC_BENCHMARK_ROOT) {
    const { measureEditor } = await import("../benchmarks/desktop.js");
    await loadProject(import.meta.env.UC_BENCHMARK_ROOT);
    await measureEditor({
      openSource,
      getView: () => editorView,
      report: async message => {
        appendLog(message, { channel: "studio" });
        await logPersistenceChain;
        showToast(message);
      },
    });
  } else {
    const session = await invoke("get_workspace_session");
    if (session?.root) await loadProject(session.root, session, true);
    else beginFirstRun();
  }
  if (!$("#logs-panel").classList.contains("hidden")) renderLogs();
} catch (error) {
  showToast(String(error), "warning");
}
