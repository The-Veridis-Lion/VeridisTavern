const routes = new Map([
    ['/api/groups/create', 'chat.group.'], ['/api/groups/edit', 'chat.group.'], ['/api/groups/delete', 'chat.group.'],
    ['/api/presets/save', 'preset.'], ['/api/presets/delete', 'preset.'], ['/api/presets/restore', 'preset.'],
    ['/api/themes/save', 'ui.themes'], ['/api/themes/delete', 'ui.themes'],
    ['/api/quick-replies/save', 'quick.replies'], ['/api/quick-replies/delete', 'quick.replies'],
    ['/savequickreply', 'quick.replies'], ['/deletequickreply', 'quick.replies'],
    ['/api/backgrounds/upload', 'media.backgrounds'], ['/api/backgrounds/rename', 'media.backgrounds'],
    ['/api/backgrounds/delete', 'media.backgrounds'], ['/api/assets/download', 'media.assets'], ['/api/assets/delete', 'media.assets'],
    ['/api/images/upload', 'media.user_images'], ['/api/images/delete', 'media.user_images'],
    ['/api/files/upload', 'user.files'], ['/api/files/delete', 'user.files'],
    ['/api/avatars/upload', 'character.avatars'], ['/api/avatars/delete', 'character.avatars'],
]);

const writes = new Map();
export const continuityWriteActivity = new EventTarget();

export function concernsContinuity(selection, dataset) {
    return selection?.datasetIds?.some(id => dataset === 'preset.' ? id.startsWith('preset.') || id.startsWith('prompt.') : id.startsWith(dataset));
}

export function hasContinuityWrites(selection) {
    return [...writes.keys()].some(dataset => concernsContinuity(selection, dataset));
}

export function beginContinuityWrite(dataset) {
    if (!dataset) return undefined;
    const notify = () => continuityWriteActivity.dispatchEvent(new CustomEvent('change', { detail: dataset }));
    writes.set(dataset, (writes.get(dataset) ?? 0) + 1);
    notify();
    return () => {
        const count = writes.get(dataset) - 1;
        if (count) writes.set(dataset, count);
        else writes.delete(dataset);
        notify();
    };
}

export function beginContinuityRouteWrite(method, path) {
    if (method === 'POST') return beginContinuityWrite(routes.get(path));
    return undefined;
}
