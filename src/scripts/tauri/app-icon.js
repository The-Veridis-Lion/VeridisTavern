import { invoke } from '../../tauri-bridge.js';
import { hostPlatform } from '../util/host-identity.js';

const families = {
    RosePath: 'rose', RoseCurtain: 'rose',
    ForestPath: 'forest', ForestCurtain: 'forest',
    DuskPath: 'dusk', DuskCurtain: 'dusk',
};

export const defaultAssistantAvatar = 'default_Assistant.png';
let currentIcon = 'RosePath';
let stockAssistant = false;
let latestCardRead = 0;

// Keep the source URL in chat records and the card itself device-independent.
export function showAvatar(image, source) {
    if (!image) return;
    const system = source === 'img/five.png' || source === 'img/logo.png';
    const assistant = typeof source === 'string' && source.startsWith('/thumbnail?type=avatar&')
        && source.endsWith('&file=' + defaultAssistantAvatar);
    if (system || assistant) {
        image.dataset.veridisAvatar = source;
        image.src = system || stockAssistant ? 'img/veridis-icons/' + currentIcon + '.png' : source;
    } else {
        delete image.dataset.veridisAvatar;
        image.src = source;
    }
}

function refreshVisibleAvatars() {
    for (const image of document.querySelectorAll('img[data-veridis-avatar]')) {
        showAvatar(image, image.dataset.veridisAvatar);
    }
}

// A saved Assistant is an editable PNG character card. Only recognize the
// original image chunks, ignoring the user's text and character metadata.
function isStockPng(buffer) {
    const data = new DataView(buffer);
    const parts = [];
    if (data.byteLength < 8 || data.getUint32(0) !== 0x89504e47 || data.getUint32(4) !== 0x0d0a1a0a) return false;
    for (let offset = 8; offset + 12 <= data.byteLength;) {
        const length = data.getUint32(offset);
        const type = String.fromCharCode(...new Uint8Array(buffer, offset + 4, 4));
        offset += 12 + length;
        if (offset > data.byteLength) return false;
        if (type === 'IEND') {
            const signature = parts.join('/');
            return signature === 'IHDR:7b3240ba/PLTE:210b9e7c/tRNS:fa1cefcc/IDAT:f4a6df16'
                || signature === 'IHDR:4c5cf69c/IDAT:32bb4d52';
        }
        if (!['tEXt', 'iTXt', 'zTXt'].includes(type)) parts.push(type + ':' + data.getUint32(offset - 4).toString(16));
    }
    return false;
}

export async function checkAssistantImage(present) {
    const request = ++latestCardRead;
    let stock = false;
    if (present) {
        try {
            const response = await fetch('/characters/' + defaultAssistantAvatar, { cache: 'reload' });
            if (response.ok) {
                const blob = await response.blob();
                if (blob.size < 1024 * 1024) stock = isStockPng(await blob.arrayBuffer());
            }
        } catch (error) {
            console.warn('Unable to check the built-in assistant image. Keeping the card image.', error);
        }
    }
    if (request === latestCardRead && stockAssistant !== stock) {
        stockAssistant = stock;
        refreshVisibleAvatars();
    }
}

export function supportsDeviceIcon() {
    return ['ios', 'android', 'windows', 'macos'].includes(hostPlatform());
}

// The OS or the native app owns this preference. Never write it to a theme,
// user data, or a settings export. A late startup read must not undo a click.
let latestRequest = 0;
export async function resolveDeviceIcon(name) {
    const request = ++latestRequest;
    const command = hostPlatform() === 'ios' ? 'ios_app_icon' : 'app_icon';
    const selected = await invoke(command, { name: name ?? null });
    if (!Object.hasOwn(families, selected)) throw new Error('Unknown app icon');
    if (request === latestRequest) {
        if (currentIcon !== selected) {
            currentIcon = selected;
            refreshVisibleAvatars();
        }
        const palette = families[selected];
        const root = document.documentElement;
        if (root.dataset.veridisPalette !== palette) {
            root.dataset.veridisPalette = palette;
            document.dispatchEvent(new Event('veridis-palette-change'));
        }
    }
    return selected;
}
