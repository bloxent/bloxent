// Only loaded when the file of an extension did not come, or too late. The panel gave it up then and shows an empty page or none at all. Here
// its page says what happened, looks whether the file can be had again, and opens it anew. Everywhere else in the panel nothing is shown.
const said = (document.documentElement.lang || 'en').slice(0, 2).toLowerCase();
const words = {
    en: ['The page {name} could not be loaded. The connection was interrupted.', 'The page {name} is taking long to load.', 'Try again'],
    ar: ['تعذّر تحميل صفحة {name}. انقطع الاتصال.', 'يستغرق تحميل صفحة {name} وقتا طويلا.', 'أعد المحاولة'],
    de: ['Die Seite {name} konnte nicht geladen werden. Die Verbindung war unterbrochen.', 'Die Seite {name} braucht lange zum Laden.', 'Noch einmal versuchen'],
    fr: ['La page {name} n’a pas pu être chargée. La connexion a été interrompue.', 'La page {name} met du temps à se charger.', 'Réessayer'],
    es: ['No se pudo cargar la página {name}. La conexión se interrumpió.', 'La página {name} tarda en cargarse.', 'Intentar de nuevo'],
    ru: ['Не удалось загрузить страницу {name}. Соединение прервалось.', 'Страница {name} загружается долго.', 'Повторить'],
    zh: ['无法加载页面 {name}，连接已中断。', '页面 {name} 加载缓慢。', '重试'],
};
const [lost, slow, again] = words[said] ?? words.en;

const areas = { server: '/server/[^/]+', account: '/account', admin: '/panel', 'admin.node': '/panel/nodes/[^/]+', 'admin.server': '/panel/servers/[^/]+', 'admin.egg': '/panel/eggs/[^/]+', 'admin.user': '/panel/users/[^/]+' };
const plain = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
/** Whether somebody stands on a page of it right now. */
export const isAt = (one, path) => one.screens.some((screen) => {
    const way = String(screen.path ?? '').split('/').filter(Boolean).map((part) => (part.startsWith('$') ? '[^/]+' : plain(part)));

    return new RegExp(`^${[areas[screen.parent ?? screen.area] ?? '/-', ...way].join('/')}(/.*)?$`).test(path);
});

const missing = new Map();
let box = null;

function draw() {
    const one = [...missing.values()].find((some) => isAt(some.one, location.pathname));
    if (box && box.dataset.id === one?.one.id && box.dataset.why === one.why) return;
    box?.remove();
    box = null;
    if (!one) return;
    box = document.createElement('div');
    Object.assign(box.dataset, { id: one.one.id, why: one.why });
    box.setAttribute('role', 'alert');
    box.dir = said === 'ar' ? 'rtl' : 'ltr';
    box.style.cssText = `position:fixed;inset-inline:1rem;bottom:${innerWidth < 640 ? 5.5 : 1}rem;z-index:50;margin-inline:auto;max-width:34rem;display:flex;flex-wrap:wrap;align-items:center;gap:.75rem 1rem;padding:.875rem 1rem;background:var(--popover,var(--card));color:var(--popover-foreground,var(--foreground));border:1px solid var(--border);border-radius:var(--radius,.625rem);font-size:.875rem;line-height:1.5`;
    const text = document.createElement('p');
    text.style.cssText = 'flex:1 1 14rem;margin:0';
    const name = one.one.screens.find((screen) => screen.nav?.label)?.nav.label ?? one.one.id;
    text.textContent = (one.why === 'slow' ? slow : lost).replace('{name}', said === 'ar' ? `\u2068${name}\u2069` : name);
    const press = document.createElement('button');
    press.type = 'button';
    press.textContent = again;
    press.style.cssText = 'padding:.5rem .875rem;background:var(--primary);color:var(--primary-foreground);border:0;border-radius:calc(var(--radius,.625rem)*.8);font:inherit;font-weight:600;cursor:pointer';
    press.onclick = () => location.reload();
    box.append(text, press);
    document.body.append(box);
}

/** Opens the page anew by itself, but only once for each file: a second time could go on for ever. */
function back(one) {
    if (!isAt(one, location.pathname)) return;
    const key = `byteprint.late.${one.entry}`;
    try {
        if (sessionStorage.getItem(key)) return;
        sessionStorage.setItem(key, '1');
    } catch {
        return;
    }
    location.reload();
}

const wait = (time) => new Promise((done) => setTimeout(done, time));

async function follow(one, why) {
    if (why === 'slow') {
        // It is still on its way. The panel no longer waits for it, so when it is here the page has to be opened anew.
        const came = await import(one.entry).then(() => true, () => false);
        if (came) {
            missing.get(one.id).came = true;

            return;
        }
        missing.set(one.id, { one, why: 'lost' });
    }
    for (let tries = 0; tries < 40; tries++) {
        await wait(tries < 5 ? 2000 : 15000);
        if (document.hidden) continue;
        const answer = await fetch(one.entry, { cache: 'reload' }).catch(() => null);
        // Gone for good means that there is a newer version; a new page knows its address.
        if (answer?.ok || answer?.status === 404) {
            missing.get(one.id).came = true;

            return;
        }
    }
}

export default function late(one, why) {
    if (missing.has(one.id)) {
        if (why === 'lost') missing.get(one.id).why = why;

        return;
    }
    missing.set(one.id, { one, why });
    if (missing.size === 1) {
        // The panel changes pages without loading anew. This runs only while something is missing.
        setInterval(() => {
            draw();
            for (const some of missing.values()) if (some.came) back(some.one);
        }, 500);
    }
    draw();
    follow(one, why);
}
