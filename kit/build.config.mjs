// Written by byp. It is replaced on every build, so change nothing here.
import { createHash } from 'node:crypto';
import { createRequire } from 'node:module';
import path from 'node:path';
import { loadConfigFromFile } from 'vite';

const own = (await loadConfigFromFile({ command: 'build', mode: 'production' }))?.config ?? {};
const flat = async (some) => { const one = await some; return Array.isArray(one) ? (await Promise.all(one.map(flat))).flat() : one ? [one] : []; };
const plugins = await flat(own.plugins);
const postcss = createRequire(createRequire(path.resolve('package.json')).resolve('vite/package.json'))('postcss');

/** Whether code could put this class on an element, also when it is put together there: `x-${kind}`, 'x-' + kind, `${kind}-open`. */
function wanted(code) {
    const begins = new Set(code.match(/[\w:-]*[-:](?=["'`$])/g)), ends = new Set([...code.matchAll(/(?:\}|["'`](?=-))([\w:-]{2,})/g)].map(([, end]) => end));
    return (name) => code.includes(name) || [...begins].some((one) => one.length > 1 && name.startsWith(one)) || [...ends].some((one) => name.endsWith(one));
}
// What stands in :not(...) is no condition: button:not(.x) also hits what has no class at all.
const classes = (selector) => [...selector.replace(/:not\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)/g, '').replace(/\[[^\]]*\]/g, (inside) => inside.includes('\\') ? inside : '').matchAll(/\.((?:\\[0-9a-f]{1,6}\s?|\\.|[\w-]|[^\x00-\x7f])+)/gi)]
    .map(([, name]) => name.replace(/\\([0-9a-f]{1,6})\s?/gi, (_, hex) => String.fromCodePoint(parseInt(hex, 16))).replace(/\\(.)/g, '$1'));

/** The rules that something drawn by `code` could need, or nothing at all. When in doubt a rule stays. */
export function first(css, code) {
    const root = postcss.parse(css), needs = wanted(code);
    const sift = (box) => box.each((node) => {
        if (node.type === 'rule') {
            if (!node.selectors.some((one) => { const all = classes(one); return !all.length || all.some(needs); })) node.remove();
        } else if (node.type === 'atrule' && node.nodes && /^(media|supports|layer|container|scope|starting-style)$/.test(node.name)) {
            const had = node.nodes.length;
            sift(node);
            // An empty layer still says where it stands among the others.
            if (had && !node.nodes.length && node.name !== 'layer') node.remove();
        }
    });
    sift(root);
    let any = false;
    root.walkRules((rule) => { any ||= !/keyframes$/.test(rule.parent.name ?? ''); });
    return any ? root.toString() : '';
}

/**
 * The panel loads client.js on every page, and the SDK lets it wait for all styles of the extension. Here it only gets those that it
 * draws with itself. A page that is loaded later brings all of them, before it draws. They come as one sheet in the old order and right
 * behind the first one, so no rule changes its place, neither against another one nor against the theme.
 */
const styles = () => ({
    name: 'byteprint-styles',
    enforce: 'post',
    generateBundle(_options, bundle) {
        const chunks = Object.values(bundle).filter((one) => one.type === 'chunk');
        for (const entry of chunks.filter((one) => one.isEntry)) {
            const early = new Set();
            const add = (file) => { if (bundle[file]?.type === 'chunk' && !early.has(file)) { early.add(file); bundle[file].imports.forEach(add); } };
            add(entry.fileName);
            // Words and plain data draw nothing, so they wait for no styles. Many start files ask for theirs on every page.
            const draws = (file, been = new Set(early)) => {
                if (been.has(file) || bundle[file]?.type !== 'chunk') return false;
                been.add(file);
                return /\bjsxs?\b|jsx-runtime|createElement|className|classList|innerHTML/.test(bundle[file].code) || bundle[file].imports.some((one) => draws(one, been));
            };
            const late = chunks.filter((one) => one.isDynamicEntry && draws(one.fileName));
            const list = /^await Promise\.all\((\[[^\]]*\])\.map\(/.exec(entry.code)?.[1];
            if (!late.length || !list) continue;
            const code = [...early].map((file) => bundle[file].code).join('\n'), pairs = [];
            const now = JSON.parse(list).map((file) => {
                const all = String(bundle[file]?.source ?? ''), few = all && first(all, code);
                if (all.length - few.length < 2000) return file;
                // Nothing to wait for, not even a request.
                if (!few && JSON.parse(list).length === 1) { pairs.push([file, '']); return ''; }
                const name = file.replace(/\.css$/, `.first.${createHash('sha256').update(few).digest('hex').slice(0, 8)}.css`);
                this.emitFile({ type: 'asset', fileName: name, source: few });
                pairs.push([file, name]);
                return name;
            }).filter(Boolean);
            if (!pairs.length) continue;
            const bring = `Promise.all(${JSON.stringify(pairs)}.map(([all,few])=>{const at=(file)=>new URL(file,import.meta.url).href,there=globalThis.__bypStyles??={};return there[at(all)]??=new Promise((done)=>{const link=document.createElement('link'),before=[...document.querySelectorAll('link,meta')].find((one)=>few?one.href===at(few):one.name===at(all));link.rel='stylesheet';link.onload=()=>done();link.onerror=()=>{link.remove();delete there[at(all)];done()};link.href=at(all);before?before.after(link):document.head.append(link)})}))`;
            // The styles set out together with the page that needs them, not after it.
            entry.code = entry.code.replace(list, () => JSON.stringify(now)).replace(/^\}\)\)\);\n/m, () => `})));${pairs.filter(([, few]) => !few).map(([all]) => `{const mark=document.createElement('meta');mark.name=new URL(${JSON.stringify(all)},import.meta.url).href;document.head.append(mark)}`).join('')}const bypStyles=()=>{${bring}};\n`)
                .replace(/\bimport\((["'`])\.\/([^"'`]+)\1\)/g, (all, _quote, file) => late.some((one) => one.fileName === file) ? `(bypStyles(),${all})` : all);
            if (!entry.code.includes('const bypStyles=')) this.error('byp could not put the styles in place.');
            for (const chunk of late) {
                chunk.code = `await ${bring};\n${chunk.code}`;
                const map = bundle[`${chunk.fileName}.map`];
                if (map?.type === 'asset') { const inside = JSON.parse(String(map.source)); map.source = JSON.stringify({ ...inside, mappings: `;${inside.mappings}` }); }
            }
        }
    },
});

export default { ...own, plugins: plugins.some(({ name }) => name === 'pterodactyl-extension-styles') ? [...plugins, styles()] : own.plugins };
