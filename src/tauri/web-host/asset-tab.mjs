export async function registerPreviewDocument(html){
 if(typeof window.__VT_LAN_BROWSER_PREVIEW__!=='function')throw Error('Preview unavailable');
 return window.__VT_LAN_BROWSER_PREVIEW__(html);
}
