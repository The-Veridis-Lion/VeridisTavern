// Operation lifetimes, including work outside the save queue (extensions and
// direct chat commits). No host I/O is awaited on the chat's critical path.
export const chatActivity = new EventTarget();
let inFlight = 0;

export function hasChatWork() {
    return inFlight > 0;
}

export function notifyChatActivity() {
    chatActivity.dispatchEvent(new Event('change'));
}

export function beginChatWork() {
    inFlight++;
    notifyChatActivity();
    return () => {
        inFlight--;
        notifyChatActivity();
    };
}
