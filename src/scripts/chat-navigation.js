// A file name cannot distinguish a slow first visit to A from a later A → B → A.
// Event listeners may themselves navigate, so never hold a lock across an await.
let latestRequest = 0;
let currentNavigation = 0;

/**
 * A newer list lookup replaces other pending lookups. The displayed conversation
 * can still finish loading until the next switch is ready to clear the view.
 */
export function prepareChatNavigation() {
    const request = ++latestRequest;
    return {
        isCurrent: () => request === latestRequest || request === currentNavigation,
        activate() {
            if (request !== latestRequest) return false;
            currentNavigation = request;
            return true;
        },
    };
}

/** Capture the current navigation without starting a new one (e.g. a redraw). */
export function captureChatNavigation() {
    const request = currentNavigation;
    return () => request === currentNavigation;
}

/** Start a new chat switch and return a predicate shared by all its async steps. */
export function beginChatNavigation() {
    currentNavigation = ++latestRequest;
    return captureChatNavigation();
}
