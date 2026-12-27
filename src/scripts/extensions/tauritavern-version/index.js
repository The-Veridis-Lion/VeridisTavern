import { DOMPurify } from '../../../lib.js';
import { CLIENT_VERSION, converter, displayVersion, reloadMarkdownProcessor } from '../../../script.js';
import {
    checkForUpdate,
    getClientVersion as getBridgeClientVersion,
    openExternalUrl,
} from '../../../tauri-bridge.js';
import { renderExtensionTemplateAsync } from '../../extensions.js';
import { translate } from '../../i18n.js';
import { stripCommandErrorPrefixes } from '../../util/command-error-utils.js';
import { isGitHubRateLimitMessage } from '../../util/github-rate-limit.js';
import { githubRateLimitStopper } from '../../util/github-rate-limit-stopper.js';
import { hostPlatform } from '../../util/host-identity.js';
import { extractErrorText, toUserFacingErrorText } from '../../util/user-facing-error.js';
import { getActiveIosPolicyCapabilities } from '../../tauritavern/ios-policy.js';

const MODULE_NAME = 'tauritavern-version';
const LINKS = Object.freeze({
    authorName: 'The-Veridis-Lion',
    repositoryUrl: 'https://github.com/The-Veridis-Lion/VeridisTavern',
    upstreamUrl: 'https://github.com/Darkatse/TauriTavern',
    discordUrl: 'https://discord.gg/hn57aFGe8h',
    telegramUrl: 'https://t.me/TauriTavern',
});

const UNKNOWN_VALUE = 'UNKNOWN';

function resolveIosUpdateCapabilities() {
    return getActiveIosPolicyCapabilities()?.updates ?? null;
}

function resolveIosAboutCapabilities() {
    return getActiveIosPolicyCapabilities()?.about ?? null;
}

function localize(key, fallback) {
    return translate(fallback, key);
}

function localizeTemplate(key, fallback, ...values) {
    const template = localize(key, fallback);
    return template.replace(/\$\{(\d+)\}/g, (_, index) => String(values[Number(index)] ?? ''));
}

function tripGitHubRateLimitIfNeeded(error) {
    const normalized = stripCommandErrorPrefixes(extractErrorText(error));
    if (!isGitHubRateLimitMessage(normalized)) {
        return false;
    }

    githubRateLimitStopper.trip();
    return true;
}

function extractCompatVersion(agent) {
    const segments = String(agent || '')
        .split(':')
        .map(segment => segment.trim())
        .filter(Boolean);

    return segments.length >= 2 ? segments[1] : UNKNOWN_VALUE;
}

function getFallbackVersion() {
    const normalized = String(displayVersion || '')
        .replace(/^(?:VeridisTavern|TauriTavern)\s*/i, '')
        .trim();

    return normalized || UNKNOWN_VALUE;
}

function buildVersionInfo(payload = null) {
    const agent = typeof payload?.agent === 'string' && payload.agent.trim()
        ? payload.agent.trim()
        : (String(CLIENT_VERSION || '').trim() || 'SillyTavern:UNKNOWN:TauriTavern');

    const packageVersion = typeof payload?.tauriVersion === 'string' && payload.tauriVersion.trim()
        ? payload.tauriVersion.trim()
        : (typeof payload?.pkgVersion === 'string' && payload.pkgVersion.trim()
            ? payload.pkgVersion.trim()
            : getFallbackVersion());

    const gitBranch = typeof payload?.gitBranch === 'string' ? payload.gitBranch.trim() : '';
    const gitRevision = typeof payload?.gitRevision === 'string' ? payload.gitRevision.trim() : '';
    const gitInfo = gitBranch && gitRevision
        ? `${gitBranch} (${gitRevision})`
        : (gitBranch || gitRevision || 'N/A');

    const compatVersion = extractCompatVersion(agent);
    const compatBaseline = `SillyTavern ${compatVersion}`;
    return {
        packageVersion,
        compatBaseline,
        gitInfo,
        appUpdatesEnabled: payload?.appUpdatesEnabled === true,
    };
}

async function resolveVersionInfo() {
    try {
        return buildVersionInfo(await getBridgeClientVersion());
    } catch (error) {
        console.warn('VeridisTavern version information is unavailable:', error);
        return buildVersionInfo();
    }
}

function renderVersionInfo(info) {
    $('#tauritavern_version_number').text(info.packageVersion);
    $('#tauritavern_compat_version').text(info.compatBaseline);
    $('#tauritavern_git_info').text(info.gitInfo);
}

async function onExportDebugBundleClick() {
    const $btn = $('#tauritavern_export_debug_bundle');
    const $icon = $btn.find('i');
    const $text = $btn.find('span');
    const defaultText = String($text.data('defaultLabel') || $text.text()).trim();

    $text.data('defaultLabel', defaultText);
    $icon.addClass('fa-spin');
    $text.text(localize('ttv_version.exporting_bundle', 'Exporting...'));
    $btn.prop('disabled', true);

    try {
        const devApi = window.__TAURITAVERN__?.api?.dev;
        if (!devApi || typeof devApi.exportBundle !== 'function') {
            throw new Error('TauriTavern host dev API exportBundle is unavailable');
        }

        if (await devApi.exportBundle()) {
            globalThis.toastr?.success?.(localize('ttv_version.export_success', 'Export completed.'));
        }
    } catch (error) {
        console.error('TauriTavern debug bundle export failed:', error);
        globalThis.toastr?.error?.(
            localizeTemplate(
                'ttv_version.export_failed',
                'Failed to export debug bundle: ${0}',
                toUserFacingErrorText(error) || extractErrorText(error),
            ),
        );
    } finally {
        $icon.removeClass('fa-spin');
        $text.text(defaultText);
        $btn.prop('disabled', false);
    }
}

async function openVersionUrl(url) {
    try {
        await openExternalUrl(url);
    } catch (error) {
        globalThis.toastr?.error?.(
            localizeTemplate(
                'ttv_version.open_link_failed',
                'Failed to open link: ${0}',
                toUserFacingErrorText(error) || extractErrorText(error),
            ),
        );
    }
}

function shouldInterceptExternalLink(event) {
    return !(event.button > 0)
        && !event.metaKey
        && !event.ctrlKey
        && !event.shiftKey
        && !event.altKey;
}

function onExternalLinkClick(event) {
    if (!shouldInterceptExternalLink(event)) {
        return;
    }

    const href = String(event.currentTarget?.href || '').trim();
    if (!href) {
        return;
    }

    event.preventDefault();
    void openVersionUrl(href);
}

function ensureMarkdownConverter() {
    return converter || reloadMarkdownProcessor();
}

function renderChangelogHtml(markdown) {
    const normalized = String(markdown || '').trim();
    if (!normalized) {
        return `<p>${localize('ttv_version.no_changelog', 'No changelog available.')}</p>`;
    }

    const html = ensureMarkdownConverter().makeHtml(normalized);
    return DOMPurify.sanitize(html);
}

function showUpdateResult(release) {
    const $result = $('#tauritavern_update_result');
    if (!$result.length) {
        return;
    }

    $('#tauritavern_update_version').text(release.version);
    $('#tauritavern_update_changelog').html(renderChangelogHtml(release.body));
    $('#tauritavern_update_release').attr('href', release.html_url);

    const download = document.getElementById('tauritavern_update_download');
    download.hidden = !release.package;
    if (release.package) {
        download.href = release.package.download_url;
        download.title = release.package.name;
    } else {
        download.removeAttribute('href');
        download.removeAttribute('title');
    }

    const status = document.getElementById('tauritavern_update_status');
    if (!release.package) {
        status.textContent = localize('ttv_version.package_unavailable', 'This release has no installer for your device and architecture.');
    } else if (hostPlatform() === 'ios') {
        status.textContent = localize(
            'ttv_version.ios_install_note',
            'Save the IPA to Files. Use the same Apple account, app identifier, and signing tool as before, then install over the current app. In AltStore Classic, use My Apps → +.',
        );
    } else {
        status.textContent = '';
    }
    status.hidden = !status.textContent;

    if ($result.is(':hidden')) {
        $result.slideDown(200);
    }
}

function hideUpdateResult() {
    const $result = $('#tauritavern_update_result');
    if ($result.length && $result.is(':visible')) {
        $result.slideUp(200);
    }
}

async function onCheckUpdateClick() {
    if (githubRateLimitStopper.isTripped()) {
        return;
    }

    const updateCaps = resolveIosUpdateCapabilities();
    if (updateCaps && updateCaps.manual_check === false) {
        globalThis.toastr?.error?.(
            localize(
                'ttv_version.check_update_disabled',
                'Manual update checking is disabled by your iOS policy.',
            ),
        );
        return;
    }

    const $btn = $('#tauritavern_check_update');
    const $icon = $btn.find('i');
    const $text = $btn.find('span');
    const defaultText = String($text.data('defaultLabel') || $text.text()).trim();

    $text.data('defaultLabel', defaultText);
    $icon.addClass('fa-spin');
    $text.text(localize('ttv_version.checking_updates', 'Checking for updates...'));
    $btn.prop('disabled', true);

    try {
        const result = await checkForUpdate('stable');
        if (result.has_update) {
            showUpdateResult(result.latest_release);
        } else {
            globalThis.toastr?.info?.(localize('ttv_version.no_update', 'No newer release is available.'));
            hideUpdateResult();
        }
    } catch (error) {
        if (tripGitHubRateLimitIfNeeded(error)) {
            return;
        }

        globalThis.toastr?.error?.(
            localizeTemplate(
                'ttv_version.check_update_failed',
                'Failed to check for updates: ${0}',
                toUserFacingErrorText(error) || extractErrorText(error),
            ),
        );
    } finally {
        $icon.removeClass('fa-spin');
        $text.text(defaultText);
        $btn.prop('disabled', false);
    }
}

jQuery(async () => {
    const container = $('#tauritavern_version_container');
    if (!container.length) {
        return;
    }

    const versionInfo = await resolveVersionInfo();
    const updateCaps = resolveIosUpdateCapabilities();
    const showAppUpdates = versionInfo.appUpdatesEnabled && updateCaps?.manual_check !== false;
    const html = await renderExtensionTemplateAsync(MODULE_NAME, 'settings', { ...LINKS, showAppUpdates });
    container.append(html);
    renderVersionInfo(versionInfo);
    // Template sanitization can discard the target on the built-in links.
    container.find('a').attr('target', '_blank');
    container.on('click', 'a[target="_blank"]', onExternalLinkClick);
    $('#tauritavern_export_debug_bundle').on('click', () => void onExportDebugBundleClick());

    const aboutCaps = resolveIosAboutCapabilities();
    if (aboutCaps && aboutCaps.git_info === false) {
        const gitRow = document.getElementById('ttv-git-row');
        if (!(gitRow instanceof HTMLElement)) {
            throw new Error('[TauriTavern][iOSPolicy] ttv-git-row not found');
        }
        gitRow.hidden = true;
    }

    if (updateCaps && updateCaps.manual_check === false) {
        const compatRow = document.getElementById('ttv-compat-row');
        if (!(compatRow instanceof HTMLElement)) {
            throw new Error('[TauriTavern][iOSPolicy] ttv-compat-row not found');
        }
        compatRow.hidden = true;

        const discordLink = document.getElementById('ttv-discord-link');
        if (!(discordLink instanceof HTMLElement)) {
            throw new Error('[TauriTavern][iOSPolicy] ttv-discord-link not found');
        }
        discordLink.hidden = true;

        const telegramLink = document.getElementById('ttv-telegram-link');
        if (!(telegramLink instanceof HTMLElement)) {
            throw new Error('[TauriTavern][iOSPolicy] ttv-telegram-link not found');
        }
        telegramLink.hidden = true;
    }

    if (!showAppUpdates) {
        return;
    }

    $('#tauritavern_check_update').on('click', onCheckUpdateClick);
    $('#tauritavern_update_dismiss').on('click', hideUpdateResult);
});
