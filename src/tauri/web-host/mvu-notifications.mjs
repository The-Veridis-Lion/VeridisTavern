// MVU 82ec094 sends these notices through the parent's toastr in Tavern Helper.
const releaseTitles = new Set([
    '[MVU]已更新独立配置界面', '[MVU] Dedicated settings panel updated',
    '[MVU]已更新自动清理旧变量功能', '[MVU] Automatic cleanup updated',
    '[MVU]已更新更多自定义 API 配置', '[MVU] More custom API options added',
    '[MVU]已更新自动清理配置', '[MVU] Automatic cleanup settings updated',
    '[MVU]已内置破限', '[MVU] Built-in jailbreak prompt added',
    '[MVU]已支持同时多次请求变量更新', '[MVU] Concurrent variable-update requests added',
]);
const variableTitles = new Set(['[MVU]变量初始化成功', '[MVU] Variable initialization succeeded']);
const loadedTitles = new Set(['[MVU]脚本加载成功', '[MVU] Script loaded']);

export function installMvuNotifications(toastr) {
    const info = toastr.info.bind(toastr);
    const success = toastr.success.bind(toastr);
    let shown = false;

    toastr.success = (message, title, options) => {
        if (!releaseTitles.has(title)) return success(message, title, options);
    };
    toastr.info = (message, title, options) => {
        if (variableTitles.has(title)) return;
        if (!loadedTitles.has(title)) return info(message, title, options);
        if (shown) return;
        shown = true;

        const toast = document.createElement('div');
        toast.setAttribute('role', 'status');
        toast.style.cssText = 'position:fixed;top:max(6px,env(safe-area-inset-top));left:50%;transform:translateX(-50%);z-index:100001;pointer-events:none;padding:4px 10px;border-radius:1em;background:#242a31;color:#fff;font:13px/1.4 system-ui;white-space:nowrap';
        document.body.append(toast);
        toast.textContent = title === '[MVU]脚本加载成功' ? 'MVU 加载成功' : 'MVU loaded';
        setTimeout(() => toast.remove(), 1500);
    };
}
