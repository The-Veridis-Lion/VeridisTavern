import { invoke } from '../../../tauri-bridge.js';
import { beginChatWork, notifyChatActivity } from '../../chat-activity.js';
import { extractErrorText } from '../../util/command-error-utils.js';
import { textFragmentsToByteChunks } from '../../../tauri/main/kernel/utf8.js';
import { commitBytes } from '../../../tauri/main/services/files/byte-commit.js';
import { serializeChatPayload } from './jsonl.js';

const INTEGRITY = 'integrity';

// Captured once for every chunk and the final write, including metadata.
let activeWriter = null;
let remoteOwner = false;
export function setChatWriter(writer, { remote = false } = {}) {
    activeWriter = remote ? null : writer;
    remoteOwner = remote && writer !== null;
    notifyChatActivity();
}

export function hasChatWriter() {
    return activeWriter !== null || remoteOwner;
}

/**
 * Host commands reject with serde-tagged `CommandError` values: `{ Variant: payload }` plain objects
 * without `message` or `stack`. Every rejection leaves this module as an Error carrying the original
 * value as `cause`; the integrity conflict is the only one callers branch on, through `code`.
 */
function toChatCommitError(error) {
    if (error instanceof Error) {
        return error;
    }
    if (error?.BadRequest === INTEGRITY) {
        return Object.assign(new Error(INTEGRITY, { cause: error }), { code: INTEGRITY });
    }
    return new Error(extractErrorText(error), { cause: error });
}

function invokeChatCommit(...args) {
    return invoke(...args).catch((error) => {
        throw toChatCommitError(error);
    });
}

export async function commitChatMetadata({ target, chatMetadata }) {
    return commitChatFragments({
        target,
        operation: { kind: 'metadata' },
        fragments: [serializeJson(chatMetadata)],
        commitReason: 'mutation',
    });
}

export async function commitChatMetadataExtension({ target, namespace, value }) {
    return commitChatFragments({
        target,
        operation: { kind: 'metadataExtension', namespace },
        fragments: [serializeJson(value)],
        commitReason: 'mutation',
    });
}

function serializeJson(value) {
    const text = JSON.stringify(value);
    if (text === undefined) throw new Error('Chat commit value must serialize to JSON');
    return text;
}

export async function commitChatPayload({ target, payload, force, commitReason }) {
    const fragments = serializeChatPayload(payload);
    return commitChatFragments({
        target,
        operation: { kind: 'payload', force },
        fragments,
        commitReason,
    });
}

// Callers capture all payload values as JSON text before this first await.
async function commitChatFragments({ target, operation, fragments, commitReason }) {
    const writer = activeWriter;
    const options = writer ? { headers: { 'x-vt-writer': writer } } : undefined;
    const finish = beginChatWork();
    await commitBytes({
        begin: () => invokeChatCommit('begin_chat_commit', { target, operation }, options),
        frames: maxChunkBytes => textFragmentsToByteChunks(fragments, maxChunkBytes),
        append: (body, frame) => invokeChatCommit('append_chat_commit_chunk', body,
            writer ? { headers: { ...frame.headers, ...options.headers } } : frame),
        finish: (sessionId, expectedSize) => invokeChatCommit('finish_chat_commit', {
            sessionId,
            expectedSize,
            commitReason,
        }, options),
        abort: sessionId => invokeChatCommit('abort_chat_commit', { sessionId }),
    }).finally(finish);
}
