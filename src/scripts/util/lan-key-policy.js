// Presentation/dispatch guard only. Native HTTPS key-manager remains the
// sole paired credential mutation authority; no route is added here.
export function isPairedLanBrowser() {
    return Reflect.get(globalThis, '__VT_LAN_BROWSER__') === true;
}

export function lanKeyGuidance({ protocol = globalThis.location?.protocol, language = globalThis.navigator?.language, apiKey = true } = {}) {
    const zh = String(language).toLowerCase().startsWith('zh');
    if (!apiKey) return zh ? '此类凭据仅可在电脑上管理；完成后再重新接管。' : 'Manage this credential on the computer and reconnect.';
    if (protocol === 'https:') return zh
        ? '手机接管使用电脑已连接的模型。修改 API Key 请点击对应服务的「管理 API 密钥」；修改后返回电脑确认连接，再重新接管。'
        : 'The phone uses the connected desktop model. Use Manage API Keys for this provider; after changes, return control, confirm the desktop connection and reconnect.';
    return zh
        ? '手机接管使用电脑已连接的模型。HTTP 不支持修改 API Key；请在电脑设置连接，或通过 HTTPS 的「管理 API 密钥」操作后重新接管。'
        : 'The phone uses the connected desktop model. HTTP cannot edit API keys. Configure the connection on the computer, or use Manage API Keys over HTTPS and reconnect.';
}

export function guardPairedConnection(notify) {
    if (!isPairedLanBrowser()) return false;
    // Startup/programmatic connect events must not write credentials or change
    // the desktop-pinned provider, nor surface repetitive startup notices.
    notify?.(lanKeyGuidance());
    return true;
}
