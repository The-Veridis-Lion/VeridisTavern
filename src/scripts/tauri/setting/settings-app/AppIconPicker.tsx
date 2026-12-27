import { useEffect, useState } from 'react';

import type { SettingsTranslate } from './SettingsContract';

const icons = [
    ['RosePath', 'Rose Path (default)'],
    ['ForestPath', 'Forest Path'],
    ['DuskPath', 'Dusk Path'],
    ['RoseCurtain', 'Rose Curtain'],
    ['ForestCurtain', 'Forest Curtain'],
    ['DuskCurtain', 'Dusk Curtain'],
] as const;

type Props = {
    resolve: (name?: string) => Promise<string>;
    tr: SettingsTranslate;
};

export function AppIconPicker({ resolve, tr }: Props) {
    const [active, setActive] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');

    useEffect(() => {
        let mounted = true;
        resolve().then(name => {
            if (mounted) setActive(name);
        }, () => {
            if (mounted) setError('Cannot read the current app icon.');
        });
        return () => { mounted = false; };
    }, [resolve]);

    async function choose(name: string) {
        if (busy || !active || active === name) return;
        setBusy(true);
        setError('');
        try {
            setActive(await resolve(name));
        } catch {
            setError('Could not change the app icon.');
        } finally {
            setBusy(false);
        }
    }

    return (
        <>
            <div id="tt-settings-app-icon" className="tt-icon-options" aria-busy={busy}>
                {icons.map(([name, label]) => (
                    <button
                        type="button"
                        key={name}
                        data-app-icon={name}
                        aria-pressed={active === name}
                        disabled={!active || busy}
                        onClick={() => void choose(name)}
                    >
                        <img src={`img/veridis-icons/${name}.png`} alt="" width="56" height="56" />
                        {tr(label)}
                    </button>
                ))}
            </div>
            <small className="tt-settings-section-note">{tr('Only on this device. The default theme and background match the icon.')}</small>
            {error && <span role="alert">{tr(error)}</span>}
        </>
    );
}
