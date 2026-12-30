/**
 * The manifest's generation_interceptor contract affects the very first
 * prompt. Do not defer these enabled extensions behind APP_READY. Other
 * third-party UI extensions keep the existing deferred activation path.
 */
export function startupGenerationInterceptors(names, manifests, disabled) {
    return names.filter(name => !disabled.includes(name)
        && typeof manifests[name]?.generate_interceptor === 'string'
        && manifests[name].generate_interceptor.trim().length > 0);
}
