// Retire the candidate's worker. Browser resources use the same authenticated
// request path on HTTP, HTTPS and browsers without Service Worker support.
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', event => event.waitUntil(self.registration.unregister()));
