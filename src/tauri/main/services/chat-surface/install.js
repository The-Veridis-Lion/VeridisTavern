// @ts-check

import { createChatDomAdapter } from '../../adapters/chat-surface/chat-dom-adapter.js';
import { createChatScrollAdapter } from '../../adapters/chat-surface/chat-scroll-adapter.js';
import { installFrontendSourceHandoff } from '../../adapters/chat-surface/frontend-source-handoff.js';
import { createChatSurfaceController } from './chat-surface-controller.js';
import { createContentPreparation } from './content-preparation.js';
import {
    getChatSurfaceParticipantRegistry,
    installChatSurfaceController,
} from './runtime.js';

/**
 * Concrete ChatSurface composition root for the SillyTavern frontend.
 *
 * @param {{
 *   root: HTMLElement;
 *   getMessages: () => any[];
 *   withFormattingBatch?: (format: () => void) => void;
 *   prepareMaterializeOptions: (input: { messages: any[]; messageIds: number[] }) => Promise<Map<number, any>>;
 *   materializeMessage: (input: any) => any;
 *   formatMessageContent: (message: any, messageId: number) => string;
 *   refreshMessageDetails: (element: HTMLElement) => void;
 *   prepareContentTransaction: (element: HTMLElement, html: string) => { content: HTMLElement; commit: () => unknown };
 *   emitEvent: (event: string, messageId: number, ...args: any[]) => Promise<void>;
 * }} deps
 */
export function installChatSurfaceRuntime({
    root,
    getMessages,
    withFormattingBatch = format => format(),
    prepareMaterializeOptions,
    materializeMessage,
    formatMessageContent,
    refreshMessageDetails,
    prepareContentTransaction,
    emitEvent,
}) {
    if (!(root instanceof HTMLElement) || typeof prepareMaterializeOptions !== 'function') {
        throw new TypeError('ChatSurface install requires a root element and materialization preparer');
    }
    installFrontendSourceHandoff(root);

    const contentPreparation = createContentPreparation({
        getMessages,
        formatMessage: formatMessageContent,
        commit(messageId, html) {
            const element = controller.getMessageElement(messageId);
            if (element) {
                const transaction = prepareContentTransaction(element, html);
                transaction.content.removeAttribute('aria-busy');
                controller.commitContent(element, transaction);
            }
        },
        refresh: refreshContent,
        onFault: error => controller.fault(error),
    });
    const domAdapter = createChatDomAdapter({
        root,
        onExternalRemoval: elements => controller.reconcileExternalRemovals(elements),
    });
    const scrollAdapter = createChatScrollAdapter(root, {
        animateTop(top, duration) {
            const host = /** @type {any} */ (globalThis);
            const jquery = host.jQuery ?? host.$;
            if (typeof jquery !== 'function') {
                throw new Error('ChatSurface animated scroll requires jQuery');
            }
            jquery(root).animate({ scrollTop: top }, duration);
        },
    });
    const controller = createChatSurfaceController({
        getMessages,
        materializeMessage,
        domAdapter,
        scrollAdapter,
        participantRegistry: getChatSurfaceParticipantRegistry(),
        contentPreparation,
    });
    installChatSurfaceController(controller, contentPreparation);

    /** @param {number} messageId */
    function updateContent(messageId) {
        const element = controller.getMessageElement(messageId);
        if (element) {
            const html = formatMessageContent(getMessages()[messageId], messageId);
            controller.updateContent(element, prepareContentTransaction(element, html));
        }
    }

    async function refreshContent() {
        const messages = getMessages();
        const canRefresh = (/** @type {any} */ message, /** @type {HTMLElement | null} */ element) => element
            && !contentPreparation.isTransient(message)
            && !element.querySelector('.reasoning_edit_textarea');
        const entries = controller.getMountedMessageIds()
            .map(messageId => ({ messageId, message: messages[messageId] }))
            .filter(({ messageId, message }) => canRefresh(message, controller.getMessageElement(messageId)));
        const messageIds = entries.map(entry => entry.messageId);
        const contents = await prepareMaterializeOptions({ messages, messageIds });
        withFormattingBatch(() => {
            for (const { messageId, message } of entries) {
                const element = controller.getMessageElement(messageId);
                // A display refresh never replaces an editor or a superseded message.
                if (getMessages()[messageId] !== message || !canRefresh(message, element)) continue;
                controller.updateContent(element, prepareContentTransaction(element, contents.get(messageId).messageHtml));
                refreshMessageDetails(element);
            }
        });
        await contentPreparation.ready(messageIds);
    }

    /** @param {number} messageId @param {string | null} [event] @param {...any} args */
    async function finishContent(messageId, event = null, ...args) {
        const message = getMessages()[messageId];
        if (contentPreparation.isTransient(message)) {
            contentPreparation.setTransient(message, false);
            updateContent(messageId);
        }
        await contentPreparation.ready([messageId]);
        if (event && getMessages()[messageId] === message) await emitEvent(event, messageId, ...args);
    }

    /**
     * @param {{ messages?: any[]; startIndex?: number; frontendSourceHandoffEvent?: string | null; isCurrent?: () => boolean }} [options]
     */
    async function render({
        messages = getMessages(),
        startIndex = 0,
        frontendSourceHandoffEvent = null,
        isCurrent = () => true,
    } = {}) {
        const mountedIds = controller.getMountedMessageIds();
        const nextIds = mountedIds.length === 0
            ? Array.from({ length: Math.max(0, messages.length - startIndex) }, (_value, index) => startIndex + index)
            : mountedIds.filter(messageId => messageId < messages.length);
        const replacements = nextIds.filter(messageId => messageId >= startIndex);
        const materializeOptionsByMessageId = await prepareMaterializeOptions({ messages, messageIds: replacements });
        if (!isCurrent()) return null;
        withFormattingBatch(() => controller.reconcile({
            indices: nextIds,
            messages,
            replaceMessageIds: replacements,
            frontendSourceHandoffEvent,
            materializeOptionsByMessageId,
        }));
        await contentPreparation.ready(controller.getMountedMessageIds());
        return Object.freeze({
            replaceMessageIds: replacements,
        });
    }

    /** @param {number} messageId */
    function rerenderMessage(messageId) {
        if (!controller.getMessageElement(messageId)) {
            return null;
        }
        controller.remountMessage(messageId);
        return controller.getMessageElement(messageId);
    }

    return Object.freeze({
        getMessageElement: controller.getMessageElement,
        adoptPreviewRewrite: controller.adoptPreviewRewrite,
        // External processors/participants may need to run even on identical source.
        canReusePlainContent(/** @type {any} */ message) {
            const registry = getChatSurfaceParticipantRegistry();
            return !contentPreparation.isTransient(message) && !contentPreparation.hasProcessors
                && registry.size === 1 && registry.has('tauritavern/html-code-preview');
        },
        getMountedMessageIds: controller.getMountedMessageIds,
        finishContent,
        refreshContent,
        reconcileMounted: controller.reconcileMounted,
        render,
        rerenderMessage,
        resetEpoch: controller.resetEpoch,
        scroll: controller.scroll,
    });
}
