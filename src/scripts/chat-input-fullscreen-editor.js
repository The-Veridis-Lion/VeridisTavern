import { getMountedCodeMirrorEditor, mountCodeMirrorEditor } from './tauri/codemirror-editor.js';
import { translate } from './i18n.js';
import { subscribeAgentRunState } from './tauritavern/agent/agent-run-controller.js';

const EXPAND_BUTTON_ID = 'send_textarea_expand';
const EDITOR_DIALOG_ID = 'tt-chat-input-editor';
const EDITOR_TITLE_ID = 'tt-chat-input-editor-title';
const EXPAND_VISIBLE_ROWS = 3;
const ROW_EPSILON_PX = 1;
const MOBILE_EXPAND_VIEWPORT_FRACTION = 1 / 3;
const TEXT_LAYOUT_PROPERTIES = [
    'direction', 'font-family', 'font-size', 'font-style', 'font-weight', 'font-stretch',
    'font-kerning', 'font-feature-settings', 'font-variation-settings', 'letter-spacing',
    'line-height', 'overflow-wrap', 'tab-size', 'text-indent', 'text-transform',
    'white-space', 'word-break', 'word-spacing',
];

function requireElement(id, type) {
    const element = document.getElementById(id);
    if (!(element instanceof type)) {
        throw new Error(`Expected #${id} to be ${type.name}`);
    }
    return element;
}

function parsePixelValue(value, propertyName) {
    const number = Number.parseFloat(value);
    if (!Number.isFinite(number)) {
        throw new Error(`Expected ${propertyName} to resolve to a pixel value, got: ${value}`);
    }
    return number;
}

function createIconButton({ className, icon, title }) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = className;
    button.title = title;
    button.setAttribute('aria-label', title);
    button.dataset.i18n = `[title]${title};[aria-label]${title}`;

    const iconElement = document.createElement('i');
    iconElement.className = `fa-solid ${icon}`;
    iconElement.setAttribute('aria-hidden', 'true');
    button.appendChild(iconElement);

    return button;
}

function createExpandButton(title) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'tt-chat-input-expand-corner interactable';
    button.title = title;
    button.setAttribute('aria-label', title);
    button.dataset.i18n = `[title]${title};[aria-label]${title}`;

    const mark = document.createElement('span');
    mark.className = 'tt-chat-input-expand-corner__mark';
    mark.setAttribute('aria-hidden', 'true');
    button.appendChild(mark);

    return button;
}

function requireInputHost(sourceTextarea) {
    const nonQRFormItems = requireElement('nonQRFormItems', HTMLElement);
    if (sourceTextarea.parentElement !== nonQRFormItems) {
        throw new Error('Expected #send_textarea to be a direct child of #nonQRFormItems');
    }

    return nonQRFormItems;
}

function positionExpandButton(button, textarea, inputHost) {
    const textareaRect = textarea.getBoundingClientRect();
    const inputHostRect = inputHost.getBoundingClientRect();
    const topOffset = Math.max(textareaRect.top - inputHostRect.top, 0);
    const rightOffset = Math.max(inputHostRect.right - textareaRect.right, 0);

    button.style.setProperty('--tt-chat-input-expand-top-offset', `${topOffset}px`);
    button.style.setProperty('--tt-chat-input-expand-right-offset', `${rightOffset}px`);
}

function getTextareaContentMetrics(textarea) {
    const style = getComputedStyle(textarea);
    const lineHeight = parsePixelValue(style.lineHeight, '#send_textarea line-height');
    const paddingTop = parsePixelValue(style.paddingTop, '#send_textarea padding-top');
    const paddingBottom = parsePixelValue(style.paddingBottom, '#send_textarea padding-bottom');
    const contentHeight = Math.max(textarea.scrollHeight - paddingTop - paddingBottom, 0);

    return { contentHeight, lineHeight };
}

function createMobileTextMeasure() {
    const measure = document.createElement('textarea');
    measure.inert = true;
    measure.setAttribute('aria-hidden', 'true');
    Object.assign(measure.style, {
        position: 'fixed',
        top: '0',
        left: '0',
        visibility: 'hidden',
        height: '0',
        minHeight: '0',
        border: '0',
        padding: '0',
        margin: '0',
        overflow: 'hidden',
        fieldSizing: 'fixed',
    });
    document.body.appendChild(measure);
    return measure;
}

function getMobileTextHeight(textarea, measure) {
    const style = getComputedStyle(textarea);
    // Measure the unexpanded layout. The live field can be clamped, and the
    // corner button adds right padding when visible.
    const textWidth = textarea.offsetWidth
        - parsePixelValue(style.borderLeftWidth, 'left border')
        - parsePixelValue(style.borderRightWidth, 'right border')
        - parsePixelValue(style.paddingLeft, 'left padding')
        - parsePixelValue(style.getPropertyValue('--tt-chat-input-base-right-padding'), 'right padding');
    measure.style.width = `${Math.max(textWidth, 1)}px`;
    for (const property of TEXT_LAYOUT_PROPERTIES) {
        measure.style.setProperty(property, style.getPropertyValue(property));
    }
    measure.wrap = textarea.wrap;
    measure.value = textarea.value;
    return measure.scrollHeight;
}

function createEditorDialog(sourceTextarea) {
    const dialog = document.createElement('dialog');
    dialog.id = EDITOR_DIALOG_ID;
    dialog.className = 'tt-chat-input-editor';
    dialog.setAttribute('aria-labelledby', EDITOR_TITLE_ID);

    const surface = document.createElement('div');
    surface.className = 'tt-chat-input-editor__surface';

    const header = document.createElement('header');
    header.className = 'tt-chat-input-editor__header';

    const title = document.createElement('div');
    title.id = EDITOR_TITLE_ID;
    title.className = 'tt-chat-input-editor__title';
    title.dataset.i18n = 'Send a message';
    title.textContent = 'Send a message';

    const actions = document.createElement('div');
    actions.className = 'tt-chat-input-editor__actions';

    const referenceButton = createIconButton({
        className: 'tt-chat-input-editor__button menu_button menu_button_icon result-control',
        icon: 'fa-message',
        title: 'Previous message',
    });
    referenceButton.setAttribute('aria-expanded', 'false');
    referenceButton.setAttribute('aria-controls', 'tt-chat-input-editor-reference');

    const collapseButton = createIconButton({
        className: 'tt-chat-input-editor__button menu_button menu_button_icon result-control',
        icon: 'fa-compress',
        title: 'Close popup',
    });
    collapseButton.dataset.ttChatInputEditorAction = 'collapse';

    const sendButton = createIconButton({
        className: 'tt-chat-input-editor__button tt-chat-input-editor__button--send menu_button menu_button_icon result-control',
        icon: 'fa-paper-plane',
        title: 'Send a message',
    });
    sendButton.dataset.ttChatInputEditorAction = 'send';

    actions.append(referenceButton, collapseButton, sendButton);
    header.append(title, actions);

    const reference = document.createElement('div');
    reference.id = 'tt-chat-input-editor-reference';
    reference.className = 'tt-chat-input-editor__reference';
    reference.hidden = true;
    reference.tabIndex = 0;
    reference.setAttribute('role', 'region');
    reference.setAttribute('aria-label', translate('Previous message'));

    const textarea = document.createElement('textarea');
    textarea.className = 'tt-chat-input-editor__textarea text_pole textarea_compact mdHotkeys height100p wide100p maximized_textarea';
    textarea.autocomplete = 'off';
    textarea.placeholder = sourceTextarea.placeholder;
    textarea.spellcheck = sourceTextarea.spellcheck;
    textarea.setAttribute('aria-label', sourceTextarea.getAttribute('aria-label') || 'Send a message');

    surface.append(header, reference, textarea);
    dialog.append(surface);
    document.body.appendChild(dialog);

    return { dialog, textarea, collapseButton, sendButton, reference, referenceButton };
}

/**
 * Installs the fullscreen editor for the main chat input.
 *
 * The fullscreen textarea is a temporary editing surface. It only commits back
 * to #send_textarea on close/send, preserving the upstream chat input event
 * contract without running the expensive composer input pipeline on every key.
 *
 * @param {object} deps
 * @param {HTMLTextAreaElement} deps.sendTextArea
 * @param {() => Promise<void>|void} deps.sendMessage
 * @param {(text: string) => boolean} deps.canSubmitGuidance
 * @param {() => boolean} deps.isMobileHost
 * @param {boolean} deps.useMobileThreshold
 * @param {() => HTMLElement|null} deps.getPreviousMessage
 * @param {() => number|null} deps.getEditorTop
 * @param {() => boolean} deps.isCurrent
 * @param {() => void} deps.onDraftChange
 * @param {(draft: object) => void} deps.onDraftCommit
 */
export function installChatInputFullscreenEditor({ sendTextArea, sendMessage, canSubmitGuidance, isMobileHost, useMobileThreshold, getPreviousMessage, getEditorTop, isCurrent, onDraftChange, onDraftCommit }) {
    if (!(sendTextArea instanceof HTMLTextAreaElement)) {
        throw new Error('sendTextArea must be an HTMLTextAreaElement');
    }
    if (typeof sendMessage !== 'function') {
        throw new Error('sendMessage must be a function');
    }
    if (typeof isMobileHost !== 'function') {
        throw new Error('isMobileHost must be a function');
    }

    const inputHost = requireInputHost(sendTextArea);
    const expandButton = createExpandButton('Expand the editor');
    expandButton.id = EXPAND_BUTTON_ID;
    expandButton.hidden = true;
    expandButton.setAttribute('aria-controls', EDITOR_DIALOG_ID);
    expandButton.setAttribute('aria-haspopup', 'dialog');
    inputHost.appendChild(expandButton);

    const { dialog, textarea, collapseButton, sendButton, reference, referenceButton } = createEditorDialog(sendTextArea);

    const syncSendAction = () => {
        getMountedCodeMirrorEditor(textarea)?.flush();
        const label = canSubmitGuidance(textarea.value) ? 'Submit guidance' : 'Send a message';
        sendButton.title = translate(label);
        sendButton.setAttribute('aria-label', translate(label));
        sendButton.dataset.i18n = `[title]${label};[aria-label]${label}`;
    };
    const editorChanged = () => {
        syncSendAction();
        onDraftChange();
    };
    textarea.addEventListener('input', editorChanged);
    subscribeAgentRunState(() => { if (dialog.open) syncSendAction(); });

    let pendingButtonFrame = 0;
    let editorMount = null;
    let composing = false;
    let mobileTextMeasure;

    const setExpandButtonVisible = (visible) => {
        if (expandButton.hidden === visible) {
            expandButton.hidden = !visible;
            sendTextArea.classList.toggle('tt-chat-input--has-expand', visible);
        }
        if (visible) {
            positionExpandButton(expandButton, sendTextArea, inputHost);
        }
    };

    const queueButtonVisibilityUpdate = () => {
        if (pendingButtonFrame) {
            return;
        }

        pendingButtonFrame = requestAnimationFrame(() => {
            pendingButtonFrame = 0;
            if (!sendTextArea.value) {
                setExpandButtonVisible(false);
                return;
            }
            if (useMobileThreshold) {
                if (!sendTextArea.offsetWidth) {
                    setExpandButtonVisible(false);
                    return;
                }
                mobileTextMeasure ??= createMobileTextMeasure();
                const textHeight = getMobileTextHeight(sendTextArea, mobileTextMeasure);
                const viewportHeight = window.visualViewport?.height ?? window.innerHeight;
                setExpandButtonVisible(textHeight >= viewportHeight * MOBILE_EXPAND_VIEWPORT_FRACTION - ROW_EPSILON_PX);
                return;
            }

            const { contentHeight, lineHeight } = getTextareaContentMetrics(sendTextArea);
            setExpandButtonVisible(contentHeight >= lineHeight * EXPAND_VISIBLE_ROWS - ROW_EPSILON_PX);
        });
    };

    const snapshot = () => {
        if (!dialog.open) return null;
        const editor = getMountedCodeMirrorEditor(textarea);
        editor?.flush({ selection: true });
        return {
            text: textarea.value,
            start: textarea.selectionStart,
            end: textarea.selectionEnd,
            direction: textarea.selectionDirection,
            editorTop: editor?.getScrollTop() ?? textarea.scrollTop,
        };
    };

    const showReference = (visible) => {
        reference.hidden = !visible;
        referenceButton.setAttribute('aria-expanded', String(visible));
        reference.textContent = visible ? getPreviousMessage()?.innerText.trim() ?? '' : '';
        getMountedCodeMirrorEditor(textarea)?.requestMeasure();
    };

    const fitVisualViewport = () => {
        const viewport = window.visualViewport;
        if (!viewport || viewport.scale !== 1) {
            dialog.style.removeProperty('--tt-chat-input-viewport-height');
            dialog.style.removeProperty('--tt-chat-input-viewport-top');
            return;
        }
        dialog.style.setProperty('--tt-chat-input-viewport-height', `${viewport.height}px`);
        dialog.style.setProperty('--tt-chat-input-viewport-top', `${viewport.offsetTop}px`);
    };

    const closeEditor = ({ focusSource = false, reason = 'collapse' } = {}) => {
        if (!dialog.open) return;
        const draft = reason === 'chat-change' ? null : snapshot();
        // Read the position while the editor is still laid out.
        if (draft) onDraftCommit(draft);
        editorMount?.abort();
        getMountedCodeMirrorEditor(textarea)?.destroy();
        editorMount = null;
        composing = false;
        dialog.close();

        if (draft) {
            const changed = sendTextArea.value !== draft.text;
            sendTextArea.value = draft.text;
            sendTextArea.setSelectionRange(draft.start, draft.end, draft.direction);
            if (changed) sendTextArea.dispatchEvent(new Event('input', { bubbles: true }));
        }
        if (focusSource) sendTextArea.focus({ preventScroll: true });
        queueButtonVisibilityUpdate();
    };

    const sendFromEditor = () => {
        if (!dialog.open || composing || !isCurrent()) return;
        closeEditor({ reason: 'send' });
        void sendMessage();
    };

    const openEditor = async () => {
        if (dialog.open || !isCurrent()) return;
        if (typeof dialog.showModal !== 'function') {
            throw new Error('HTML dialog modal API is required for the chat input fullscreen editor.');
        }

        textarea.value = sendTextArea.value;
        textarea.placeholder = sendTextArea.placeholder;
        referenceButton.hidden = !getPreviousMessage();
        showReference(false);
        syncSendAction();

        const editorTop = getEditorTop();
        fitVisualViewport();
        dialog.showModal();
        textarea.focus({ preventScroll: true });
        textarea.setSelectionRange(sendTextArea.selectionStart, sendTextArea.selectionEnd, sendTextArea.selectionDirection);
        if (editorTop !== null) textarea.scrollTop = editorTop;
        editorMount = new AbortController();
        const { signal } = editorMount;
        for (const event of ['resize', 'scroll']) {
            window.visualViewport?.addEventListener(event, fitVisualViewport, { signal });
        }
        const editor = await mountCodeMirrorEditor(textarea, { signal, onChange: editorChanged });
        if (!signal.aborted) editor?.setScrollTop(editorTop);
    };

    expandButton.addEventListener('click', (event) => {
        event.preventDefault();
        void openEditor().catch(error => {
            console.error('Failed to initialize the fullscreen chat editor', error);
            toastr.error(String(error));
        });
    });

    collapseButton.addEventListener('click', () => {
        closeEditor({ focusSource: !isMobileHost(), reason: 'collapse' });
    });

    referenceButton.addEventListener('mousedown', (event) => event.preventDefault());
    referenceButton.addEventListener('click', () => showReference(reference.hidden));
    sendButton.addEventListener('click', sendFromEditor);
    dialog.addEventListener('compositionstart', () => {
        composing = true;
    }, { capture: true });
    dialog.addEventListener('compositionend', () => {
        composing = false;
        onDraftChange();
    }, { capture: true });

    // Capture before CodeMirror handles Mod-Enter as an editor command.
    dialog.addEventListener('keydown', (event) => {
        // Some IMEs report 229 after compositionend. Leave candidate confirmation
        // and cancellation to the browser, without also running editor shortcuts.
        if ((event.key === 'Enter' || event.key === 'Escape') && (composing || event.isComposing || event.keyCode === 229)) {
            event.stopPropagation();
            return;
        }
        const origin = event.composedPath()[0];
        if (origin !== textarea && !(origin instanceof Element && origin.closest('.cm-content'))) return;
        if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey) {
            event.preventDefault();
            event.stopPropagation();
            sendFromEditor();
        }
    }, { capture: true });

    dialog.addEventListener('keydown', (event) => {
        event.stopPropagation();
        if (event.key === 'Escape' && !event.defaultPrevented) {
            event.preventDefault();
            closeEditor({ focusSource: !isMobileHost(), reason: 'cancel' });
        }
    });

    dialog.addEventListener('cancel', (event) => {
        event.preventDefault();
        if (!composing) closeEditor({ focusSource: !isMobileHost(), reason: 'cancel' });
    });

    sendTextArea.addEventListener('input', queueButtonVisibilityUpdate);
    window.addEventListener('resize', queueButtonVisibilityUpdate);
    if (useMobileThreshold) {
        window.visualViewport?.addEventListener('resize', queueButtonVisibilityUpdate);
        document.fonts?.addEventListener('loadingdone', queueButtonVisibilityUpdate);
    }
    const inputResizeObserver = typeof ResizeObserver === 'function'
        ? new ResizeObserver(queueButtonVisibilityUpdate)
        : null;
    inputResizeObserver?.observe(sendTextArea);
    inputResizeObserver?.observe(inputHost);
    queueButtonVisibilityUpdate();

    return {
        open: openEditor,
        close: closeEditor,
        snapshot,
        refresh: queueButtonVisibilityUpdate,
    };
}
