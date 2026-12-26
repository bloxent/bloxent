#!/bin/sh
# byp validate on a theme whose own vite.config makes modules: plugins (nested, promised, only for builds), an alias, a define.
# A file that is really missing must still end in one clear sentence. Needs Node, no panel.
# Then what the build leaves in the styles of the start file.
# Usage: sh bench/plugins.sh <byp> [new folder]
byp=$1 top=${2:-plugins-try} bad=0
mkdir -p "$top" && cd "$top" || exit 1
BYP_HOME=${BYP_HOME:-$(pwd)/home}; export BYP_HOME
says() { if grep -q "$2" "$1"; then echo "ok   $3"; else echo "FAIL $3"; tail -n 12 "$1"; bad=1; fi; }
"$byp" create made --template layout --yes >made.log 2>&1 && cd made || { cat made.log; exit 1; }
cat >vite.config.mjs <<'END'
import { defineThemeConfig } from '@pterodactyl/sdk/vite';

const makes = (name, text, more) => ({ name: `makes-${name}`, resolveId: (id) => id === `virtual:${name}` ? `\0${id}` : null,
    load: (id) => id === `\0virtual:${name}` ? `export default ${JSON.stringify(text)};` : null, ...more });
class Late { constructor() { this.name = 'late'; this.apply = 'build'; } resolveId(id) { return id === 'virtual:late' ? '\0virtual:late' : null; }
    load(id) { return id === '\0virtual:late' ? 'export default "late";' : null; } }
const base = defineThemeConfig({ entry: 'src/theme.tsx', stylesheet: 'src/theme.css',
    plugins: [makes('one', 'one'), [Promise.resolve([makes('two', 'two', { apply: 'build' })]), false], new Late()] });

export default () => ({ ...base, define: { __WORD__: '"defined"' }, resolve: { alias: { '~own': new URL('./src/words', import.meta.url).pathname.replace(/^\/(\w:)/, '$1') } } });
END
mkdir -p src/words && echo "export default 'aliased';" >src/words/three.ts
cat >src/made.d.ts <<'END'
declare module 'virtual:*' { const text: string; export default text; }
declare module '~own/*' { const text: string; export default text; }
declare const __WORD__: string;
END
cp src/views/SearchBox.tsx ../first.tsx
{ echo "import one from 'virtual:one';
import two from 'virtual:two';
import late from 'virtual:late';
import three from '~own/three';"; sed "s/^\( *\)Search\$/\1{[one, two, late, three, __WORD__].join(' ')}/" ../first.tsx; } >src/views/SearchBox.tsx
"$byp" validate >../good.log 2>&1; code=$?
[ $code = 0 ] || { echo "FAIL validate ended with $code"; bad=1; }
says ../good.log 'all fine' 'parts with modules of the own plugins are drawn'
{ echo "import gone from './not-there';"; sed "s/^\( *\)Search\$/\1{gone}/" ../first.tsx; } >src/views/SearchBox.tsx
"$byp" validate >../gone.log 2>&1 && { echo "FAIL a missing file passed"; bad=1; }
says ../gone.log 'not-there' 'a missing file is named'
tail -n 8 ../gone.log
cat >styles.mjs <<'END'
const { first } = await import('./.kit/build.config.mjs');
let bad = 0;
const t = (css, code, stays) => { const got = first(css, code).replace(/\s+/g, ' ').trim(), want = stays ? css : ''; if (got !== want) bad = 1; console.log(got === want ? 'ok  ' : 'FAIL', stays ? 'stays' : 'waits', css); };
t('.x{a:b}', '"y"', false); t('@media print{.x{a:b}}', '"y"', false); t('.y .x{a:b}', '"y"', true); t('.y .x{a:b}', '"z"', false);
t(':root{--a:1}', '"y"', true); t('button:not(.x){a:b}', '"y"', true); t('.x:not(.y:not(:is(.z))){a:b}', '"y"', false);
t('.md\\:flex{a:b}', '"md:flex"', true); t('.x-open{a:b}', '`x-${kind}`', true); t('.x-open{a:b}', 'kind + "-open"', true);
process.exit(bad);
END
node styles.mjs || bad=1
exit $bad
