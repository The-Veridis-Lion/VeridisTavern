// This script runs as soon as the splash DOM exists, independently of the module graph.
(async () => {
    const pending = window.__VT_SPLASH_CSS__;
    delete window.__VT_SPLASH_CSS__;
    const cover = document.getElementById('preloader');
    const spinner = cover?.querySelector('#load-spinner');
    if (!pending || !spinner) return;

    const hook = /#(?:preloader|loader|load-spinner)\b|\.splash-(?:screen|logo|message)\b/;
    const css = await pending;
    if (!css || !hook.test(css) || !cover.isConnected || document.getElementById('custom-style')) return;

    // Constructed sheets ignore @import. Only splash rules, keyframes and theme variables
    // belong on the cover. The regular theme loader still owns the rest of the page.
    const parsed = new CSSStyleSheet();
    parsed.replaceSync(css);
    function splashRules(rules) {
        const result = [];
        for (const rule of rules) {
            if (rule instanceof CSSKeyframesRule || hook.test(rule.selectorText || '')) {
                result.push(rule.cssText);
            } else if (rule instanceof CSSStyleRule) {
                const variables = Array.from(rule.style).filter(name => name.startsWith('--'));
                if (variables.length) {
                    const props = variables.map(name => name + ':' + rule.style.getPropertyValue(name)
                        + (rule.style.getPropertyPriority(name) ? ' !important' : '') + ';');
                    result.push(rule.selectorText + '{' + props.join('') + '}');
                }
            } else if (rule.cssRules) {
                const nested = splashRules(rule.cssRules);
                if (nested) result.push(rule.cssText.split('{', 1)[0] + '{' + nested + '}');
            }
        }
        return result.join('\n');
    }

    const style = document.createElement('style');
    style.textContent = splashRules(parsed.cssRules);
    // Removing the cover also removes this temporary stylesheet, including on errors.
    cover.append(style);

    // Share the CSS image request and WebView HTTP cache. No proxy, extra credentials,
    // or wait on the network. For a missing remote image keep a local loading indicator.
    const background = getComputedStyle(spinner).backgroundImage;
    const url = /^url\("(https?:\/\/[^"\\]+)"\)$/.exec(background)?.[1];
    if (!url) return;
    const image = new Image();
    spinner.classList.add('vt-splash-pending');
    image.onload = () => spinner.classList.remove('vt-splash-pending');
    image.src = url;
})().catch(() => {
    // Core startup will still apply the verified settings snapshot.
}).finally(() => document.documentElement.classList.remove('vt-reading-splash'));
