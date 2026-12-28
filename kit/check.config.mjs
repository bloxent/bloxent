// Written by blx. It is replaced on every check, so change nothing here.
import { loadConfigFromFile } from 'vite';
import { defineConfig } from 'vitest/config';
import { pterodactylTestAliases, pterodactylTestDirectory, pterodactylTestSetup } from '@pterodactyl/sdk/vitest';

// What the theme's own vite.config adds, or a part that builds could not be drawn. The panel's plugins only write its files.
const own = (await loadConfigFromFile({ command: 'build', mode: 'production' }))?.config ?? {};
const flat = async (some) => { const one = await some; return Array.isArray(one) ? (await Promise.all(one.map(flat))).flat() : one ? [one] : []; };
const plugins = (await flat(own.plugins)).filter(({ name }) => !name?.startsWith('pterodactyl-'))
    // Drawing is no build to vite, which would leave these out.
    .map((plugin) => plugin.apply === 'build' ? Object.create(plugin, { apply: { value: undefined, enumerable: true } }) : plugin);
const alias = own.resolve?.alias ?? [];
const define = Object.fromEntries(Object.entries(own.define ?? {}).filter(([name]) => !name.includes('NODE_ENV')));

export default defineConfig({
    plugins, define,
    server: { fs: { allow: [process.cwd(), pterodactylTestDirectory] } },
    resolve: { alias: [...pterodactylTestAliases(), ...(Array.isArray(alias) ? alias : Object.entries(alias).map(([find, replacement]) => ({ find, replacement })))] },
    test: { environment: 'jsdom', setupFiles: [pterodactylTestSetup], include: ['.kit/check.spec.tsx'],
        // A busy computer is no broken part.
        testTimeout: 60_000, hookTimeout: 60_000 },
});
