import { DEFAULT_AGENT_PROFILE_ID } from '../../../tauritavern/agent/agent-system-settings.js';
import { subscribeAgentRunState } from '../../../tauritavern/agent/agent-run-controller.js';
import { subscribeLlmConnectionsChanged } from '../../../tauritavern/agent/llm-connection-events.js';
import { reportAgentSystemError, requireAgentApi } from './host-api';
import { AGENT_TOGGLE_ICON } from './agent-icon';
import { translateAgentSystem as tr } from './i18n';
import { openAgentSystemPanel } from './panel-popup';
import type { AgentSystemEntryController } from './AgentSystemEntryController';

const BUTTON_ID = 'ttas_agent_send_toggle';
const LONG_PRESS_MS = 550;
const LONG_PRESS_MOVE_TOLERANCE_PX = 10;
const LONG_PRESS_CLICK_SUPPRESS_MS = 800;

export function mountChatInputAgentToggle(controller: AgentSystemEntryController): void {
    let activeRun: TauriTavernAgentRunHandle | null = null;
    let checkedProfile: TauriTavernAgentProfileSummary | undefined;
    let profileReady = false;
    let readinessCheck = 0;

    const rightSendForm = document.getElementById('rightSendForm');
    const sendButton = document.getElementById('send_but');
    if (!(rightSendForm instanceof HTMLElement) || !(sendButton instanceof HTMLElement)) {
        throw new Error(tr('sendFormNotFound'));
    }

    const button = document.createElement('button');
    button.id = BUTTON_ID;
    button.type = 'button';
    button.className = 'ttas-agent-send-toggle interactable displayNone';
    button.innerHTML = `${AGENT_TOGGLE_ICON}<span class="ttas-agent-send-toggle-status" aria-hidden="true"></span>`;
    rightSendForm.insertBefore(button, sendButton);

    let longPressTimer: ReturnType<typeof setTimeout> | null = null;
    let longPressPointerId: number | null = null;
    let longPressStartX = 0;
    let longPressStartY = 0;
    let suppressClickUntil = 0;

    const clearLongPress = (): void => {
        if (longPressTimer !== null) {
            clearTimeout(longPressTimer);
            longPressTimer = null;
        }
        if (longPressPointerId !== null && button.hasPointerCapture?.(longPressPointerId)) {
            button.releasePointerCapture(longPressPointerId);
        }
        longPressPointerId = null;
    };

    const openPanel = (): void => {
        try {
            openAgentSystemPanel();
        } catch (error) {
            reportAgentSystemError(error);
        }
    };

    const syncVisibility = (): void => {
        const { settings } = controller.getSnapshot();
        button.classList.toggle('displayNone', !profileReady || settings.chatInputToggleHidden || sendButton.classList.contains('displayNone'));
    };
    const sendButtonObserver = new MutationObserver(syncVisibility);
    sendButtonObserver.observe(sendButton, { attributes: true, attributeFilter: ['class'] });

    const render = (): void => {
        const enabled = controller.getSnapshot().settings.agentModeEnabled;
        const label = activeRun
            ? tr('agentRunActive')
            : (enabled ? tr('agentModeOn') : tr('agentModeOff'));
        button.classList.toggle('active', enabled);
        button.classList.toggle('running', Boolean(activeRun));
        button.setAttribute('aria-pressed', String(enabled));
        button.setAttribute('aria-label', label);
        button.dataset.ttasState = activeRun ? 'running' : (enabled ? 'on' : 'off');
        button.dataset.ttasLabel = label;
        button.title = label;
    };

    button.addEventListener('pointerdown', (event) => {
        if (event.button !== 0) {
            return;
        }

        clearLongPress();
        longPressPointerId = event.pointerId;
        longPressStartX = event.clientX;
        longPressStartY = event.clientY;
        button.setPointerCapture?.(event.pointerId);
        longPressTimer = setTimeout(() => {
            longPressTimer = null;
            suppressClickUntil = Date.now() + LONG_PRESS_CLICK_SUPPRESS_MS;
            openPanel();
        }, LONG_PRESS_MS);
    });

    button.addEventListener('pointermove', (event) => {
        if (longPressPointerId !== event.pointerId || longPressTimer === null) {
            return;
        }

        const deltaX = event.clientX - longPressStartX;
        const deltaY = event.clientY - longPressStartY;
        if (Math.hypot(deltaX, deltaY) > LONG_PRESS_MOVE_TOLERANCE_PX) {
            clearLongPress();
        }
    });

    button.addEventListener('pointerup', clearLongPress);
    button.addEventListener('pointercancel', clearLongPress);
    button.addEventListener('lostpointercapture', clearLongPress);

    button.addEventListener('click', (event) => {
        if (Date.now() < suppressClickUntil) {
            suppressClickUntil = 0;
            event.preventDefault();
            event.stopPropagation();
            return;
        }

        if (profileReady) {
            void controller.toggleAgentMode();
        }
    });

    function refreshProfileReadiness(force = false): void {
        const { settings, profiles } = controller.getSnapshot();
        // The host always supplies this read-only fallback, even before Agent setup.
        const profile = profiles.find(item => item.id === settings.activeProfileId
            && item.id !== DEFAULT_AGENT_PROFILE_ID && item.directRunnable !== false);
        if (!force && profile === checkedProfile) {
            return;
        }
        if (profile?.id !== checkedProfile?.id) {
            profileReady = false;
        }
        checkedProfile = profile;
        const currentCheck = ++readinessCheck;
        if (!profile) {
            return;
        }
        void requireAgentApi().profiles.diagnose({ profileId: profile.id }).then(health => {
            if (currentCheck === readinessCheck) {
                profileReady = health.directRunAvailable;
                syncVisibility();
            }
        }).catch(error => {
            if (currentCheck === readinessCheck) {
                profileReady = false;
                syncVisibility();
                console.error('[AgentSystem] Failed to check chat profile readiness', error);
            }
        });
    }

    controller.subscribe(() => {
        refreshProfileReadiness();
        syncVisibility();
        render();
    });
    subscribeLlmConnectionsChanged(() => refreshProfileReadiness(true));

    subscribeAgentRunState((state) => {
        activeRun = state.activeRun;
        render();
    });

    refreshProfileReadiness();
    syncVisibility();
    render();
}
