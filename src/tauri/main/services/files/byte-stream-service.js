// @ts-check
import { readByteResponse } from '../../kernel/byte-protocol.js';

/**
 * @param {{ invoke: Function }} deps
 */
export function createByteStreamService({ invoke }) {
    if (typeof invoke !== 'function') {
        throw new Error('Tauri invoke API is unavailable');
    }

    /**
     * @param {number} rid A host byte resource, drained with `read_bytes`.
     * @param {{ readAhead?: boolean }} [options]
     */
    function createByteStream(rid, { readAhead = false } = {}) {
        let closed = false;
        /** @type {Promise<Uint8Array> | undefined} */
        let pending;

        async function readChunk() {
            return readByteResponse(await invoke('read_bytes', { rid }));
        }

        async function closeOnce() {
            if (closed) {
                return;
            }

            closed = true;
            pending = undefined;
            await invoke('plugin:resources|close', { rid });
        }

        return new ReadableStream({
            async pull(controller) {
                if (closed) {
                    return;
                }

                try {
                    const bytes = await (pending ?? readChunk());
                    pending = undefined;
                    if (closed) return;
                    if (bytes.byteLength === 0) {
                        await closeOnce();
                        controller.close();
                        return;
                    }

                    if (readAhead) {
                        // Start the next native read before the consumer decodes
                        // this block. Disable the stream's own queue in this mode.
                        pending = readChunk();
                        // A cancelled consumer may never pull again. Keep the
                        // original rejection for the next pull's error path.
                        void pending.catch(() => {});
                    }
                    controller.enqueue(bytes);
                } catch (error) {
                    try {
                        await closeOnce();
                    } catch (closeError) {
                        throw new AggregateError([error, closeError], 'Failed to read and close resource');
                    }
                    throw error;
                }
            },
            async cancel() {
                await closeOnce();
            },
        }, {
            highWaterMark: readAhead ? 0 : 1,
        });
    }

    /** @param {string} name */
    async function createChatBackupDownloadStream(name) {
        const rid = await invoke('open_chat_backup_download', { name });
        return createByteStream(rid);
    }

    return {
        createChatBackupDownloadStream,
        createByteStream,
    };
}
