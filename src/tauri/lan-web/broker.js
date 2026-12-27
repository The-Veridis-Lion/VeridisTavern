import { invoke } from '../../tauri-bridge.js';
import { setChatWriter } from '../../scripts/tauri/chat/commit.js';

// This module only runs in the desktop window. The browser has no invoke bridge.
let active;
let notice;
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

let resuming = false;
export async function readLanStatus() {
    const status = await invoke('lan_web_status');
    const paired = status.pending.find(request => request.remembered);
    if (paired && !active && !resuming && !status.busy && !status.owner) {
        resuming = true;
        try {
            return await approvePhone(paired.ip, paired.code);
        } catch (error) {
            status.error = '电脑正在使用或交接未完成。请先完成编辑并检查模型连接。 / Finish editing on the computer and check the model connection.';
        } finally {
            resuming = false;
        }
    }
    if (notice) status.error = notice;
    return status;
}

async function returnToDesktop(grant, force) {
    if (grant.closing) return grant.closing;
    grant.closing = (async () => {
        try {
            if (grant.fullFrontend) await grant.desktop.endFullHandoff(force);
            else await grant.desktop.endHandoff(force);
        } catch (error) {
            notice = '无法确认最后一次保存，请在电脑检查聊天。 / Could not confirm the last save. Check the chat on this computer.';
            if (!force) {
                grant.saveFailed = true;
                throw error;
            }
        }
        // Keep the mutation permit until all admitted writes have left the host.
        let libraryChanged;
        for (let n = 0; ; n++) {
            try {
                libraryChanged = await invoke('lan_web_released', { writer: grant.writer });
                break;
            } catch (error) {
                if (n >= 99 || error !== 'Wait for disk operation') throw error;
                await wait(100);
            }
        }
        try { if (grant.fullFrontend) await grant.desktop.finishFullHandoff(libraryChanged); }
        catch(error) { notice = 'Could not reload the last browser chat. Reopen it on the computer.'; }
        finally { setChatWriter(null); active = null; }
    })();
    try {
        return await grant.closing;
    } finally {
        grant.closing = null;
    }
}

// Keep one projection per grant. A cursor miss or a new chat always returns a
// full view. Sending just the changed suffix also covers deletions and edits.
function incrementalView(grant, action, current) {
    const last = grant.previous;
    grant.previous = current;
    if (!last || action.kind !== 'snapshot' || action.after !== last.revision
        || last.character !== current.character || last.chat !== current.chat) return current;
    let prefix = 0;
    for (; prefix < Math.min(last.messages.length, current.messages.length); prefix++) {
        const a = last.messages[prefix];
        const b = current.messages[prefix];
        if (a.index !== b.index || a.name !== b.name || a.text !== b.text || a.user !== b.user
            || a.swipe !== b.swipe || a.swipes !== b.swipes || a.image !== b.image) break;
    }
    return { ...current, base: last.revision, prefix, messages: current.messages.slice(prefix) };
}

async function run(grant, job) {
    let result = null;
    let error = false;
    try {
        result = await grant.desktop.runPhoneAction(job.action);
        if (job.action.kind !== 'media') result = incrementalView(grant, job.action, result);
    } catch {
        // Never put an arbitrary provider error or backend exception on the wire.
        error = true;
    }
    if (active === grant && !grant.closing) {
        await invoke('lan_web_complete', { ticket: job.ticket, result, error });
    }
}

async function pump(grant) {
    while (active === grant && !grant.closing) {
        const job = await invoke('lan_web_next', { writer: grant.writer });
        if (active !== grant || grant.closing) break;
        if (job?.kind === 'release' || job?.kind === 'closed') {
            await returnToDesktop(grant, job.force !== false);
            break;
        }
        if (job?.kind === 'action') await run(grant, job);
        else await wait(100);
    }
}

export async function approvePhone(ip, code) {
    if (active) throw new Error('Phone already connected');
    const desktop = await import('./desktop.js');
    await desktop.prepareHandoff();
    let status;
    try {
        status = await invoke('lan_web_decide', { ip, code, approve: true });
        if (!status.writer) throw new Error('Grant expired');
    } catch (error) {
        desktop.cancelHandoff();
        throw error;
    }
    notice = null;
    setChatWriter(status.writer, {remote: !!status.full_frontend});
    const grant = { writer: status.writer, desktop, fullFrontend: !!status.full_frontend };
    active = grant;
    if (grant.fullFrontend) {
        try {
            await invoke('lan_web_full_ready', {
                writer: grant.writer,
                plan: await grant.desktop.prepareFullProvider(),
                themeCss: grant.desktop.activeThemeCss(),
            });
        }
        catch(error) { await revoke('lan_web_revoke'); throw error; }
    }
    void pump(grant).catch(async () => {
        if (active !== grant || grant.closing) return;
        notice ||= '连接中断，请在电脑收回控制。 / Connection interrupted. Take back control here.';
        // An interrupted job must also relinquish the disk and sync permits.
        // A failed ordinary save needs a human decision on the desktop.
        if (!grant.saveFailed) {
            const original = notice;
            try {
                await revoke('lan_web_revoke');
                if (!active && notice === original) {
                    notice = '连接中断，电脑已收回控制。请检查最后一次保存。 / Disconnected. Control returned to the computer. Check the last save.';
                }
            } catch {
                // The desktop still offers an explicit retry if the host is busy.
            }
        }
    });
    return status;
}

async function revoke(command) {
    const grant = active;
    await invoke(command);
    if (grant) {
        if (grant.closing) await grant.closing.catch(() => {});
        if (active === grant) await returnToDesktop(grant, true);
    }
    return readLanStatus();
}

export const releasePhone = () => revoke('lan_web_revoke');
export function stopLanWeb() {
    notice = null;
    return revoke('lan_web_stop');
}
