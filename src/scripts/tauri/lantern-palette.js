// Only transform the shipped Lantern colors, including paint values in its inline
// SVGs. The stored CSS, theme file, font, vector paths and geometry stay intact.
const lanternCssHash = 3376017301042461;
const colors = {
    //                           Rose                   Forest                Dusk
    main_text_color:         ['rgba(66,35,39,1)',      'rgba(27,54,47,1)',    'rgba(47,41,75,1)'],
    italics_text_color:      ['rgba(132,65,65,1)',     'rgba(55,97,80,1)',    'rgba(88,71,132,1)'],
    underline_text_color:    ['rgba(138,43,49,1)',     'rgba(24,96,78,1)',    'rgba(85,61,153,1)'],
    quote_text_color:        ['rgba(124,31,60,1)',     'rgba(20,91,72,1)',    'rgba(86,56,145,1)'],
    blur_tint_color:         ['rgba(255,246,228,1)',   'rgba(239,248,235,1)', 'rgba(245,241,255,1)'],
    chat_tint_color:         ['rgba(252,225,187,0.16)','rgba(188,226,207,0.16)','rgba(217,206,249,0.16)'],
    user_mes_blur_tint_color:['rgba(255,229,194,0.97)','rgba(211,237,212,0.97)','rgba(229,221,252,0.97)'],
    bot_mes_blur_tint_color: ['rgba(255,249,235,0.97)','rgba(246,252,240,0.97)','rgba(251,248,255,0.97)'],
    shadow_color:            ['rgba(78,26,39,0.10)',   'rgba(18,62,49,0.10)', 'rgba(45,33,80,0.10)'],
    border_color:            ['rgba(136,66,43,0.22)',  'rgba(42,99,74,0.22)', 'rgba(85,65,141,0.22)'],
};

// Preserve the alpha suffix and semantic colors of confirm/cancel controls.
const inks = {
    '591d32': ['123f38','312952'], 'da955c': ['99c396','afa2db'],
    'ffe6bc': ['eaffdf','f2ecff'], '86314a': ['256656','524385'],
    'ffc477': ['cbeca2','dabfff'], 'ffcf86': ['d7f59e','e1caff'],
    'cfa582': ['94bba4','b7adce'], '9f5b41': ['467656','78619f'],
    'b76331': ['478454','7e61ba'], '782440': ['185442','523c81'],
    '87401f': ['37643f','644786'], 'bc8c5e': ['7ba387','9483bc'],
    'fff8eb': ['f2f9ec','f7f3ff'], 'dfb88f': ['a0c6aa','c6bade'],
    'fffcf3': ['f8fdf5','fcfaff'], '422327': ['1b362f','2f294b'],
    'b77a55': ['6a977f','9986c1'], '8b2142': ['11624b','563894'],
    'fffbef': ['f6fcf2','fbf8ff'], '64253b': ['194c3e','493078'],
    'ce956e': ['8db698','aa99cd'], 'f4dab3': ['cfe9cf','e2d9fa'],
    'bd7548': ['60976d','9579c6'], '78213d': ['11513e','523476'],
    'fff5e4': ['edf7ea','f4effe'], 'c69062': ['7fa68a','a591cc'],
    '492632': ['1e3a32','33294e'], '906461': ['536f63','716487'],
    '8e2342': ['1a7059','66449a'], '7d2d46': ['235e50','493977'],
    'f6dbb9': ['d2ebd4','e8defc'], '75233e': ['175540','523980'],
    'ffc46e': ['b5e992','d2b7ff'], 'd77227': ['498d54','8662be'],
    'ffefd1': ['edffe2','f5eeff'], 'ff946c': ['b5ed93','dcb0ff'],
};

// Color pickers serialize rgba with spaces and may shorten 0.10 to 0.1.
function sameRgba(actual, original) {
    if (actual === original) return true;
    const values = /^rgba\(([^()]+)\)$/i.exec(String(actual))?.[1].split(',');
    if (values?.length !== 4) return false;
    const expected = original.slice(5, -1).split(',');
    return values.every((v, n) => v.trim() !== '' && Number(v) === Number(expected[n]));
}

export function lanternPresentation(settings, hash) {
    const family = document.documentElement.dataset.veridisPalette;
    const index = family === 'forest' ? 1 : family === 'dusk' ? 2 : 0;
    if (!index || settings.theme !== 'Veridis Lantern' || hash(settings.custom_css) !== lanternCssHash) return null;
    const result = {};
    for (const [key, shades] of Object.entries(colors)) {
        if (!sameRgba(settings[key], shades[0])) return null;
        result[key] = shades[index];
    }
    result.custom_css = settings.custom_css.replace(/(#|%23)([0-9a-f]{6})/gi, (original, prefix, hex) => {
        const pair = inks[hex.toLowerCase()];
        return pair ? prefix + pair[index - 1] : original;
    });
    return result;
}
