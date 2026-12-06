/// <reference types="vitest/config" />
import path from 'path';

import { lingui, linguiTransformerBabelPreset } from '@lingui/vite-plugin';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import babel from '@rolldown/plugin-babel';

import { defineConfig } from 'vite';
// https://vitejs.dev/config/
export default defineConfig({
  // Rolldown dev bundler for the app; disabled under vitest because it
  // chokes on legacy CJS deps (rimraf@2 octal literals) in test transforms.
  experimental: process.env.VITEST ? undefined : { bundledDev: true },
  plugins: [
    tailwindcss(),
    react(),
    lingui(),
    babel({
      presets: [linguiTransformerBabelPreset()],
    }),
  ],
  resolve: {
    alias: {
      '@': path.resolve(__dirname, './src'),
      '@tabler/icons-react': '@tabler/icons-react/dist/esm/icons/index.mjs',
    },
  },
  // Ensure dnd-kit packages are prebundled (bare specifiers break under bundledDev).
  optimizeDeps: {
    include: [
      '@dnd-kit/react',
      '@dnd-kit/react/sortable',
      '@dnd-kit/dom',
      '@dnd-kit/abstract',
    ],
  },
  test: {
    // Vitest configuration options
    globals: true, // Use global APIs like describe, it, expect
    environment: 'node', // Important for tree-sitter which needs Node APIs
    // Default Vitest excludes, plus local worktrees that would re-run stale copies.
    exclude: [
      '**/.delta/**',
      '**/node_modules/**',
      '**/dist/**',
      '**/cypress/**',
      '**/.{idea,git,cache,output,temp}/**',
      '**/{karma,rollup,webpack,vite,vitest,jest,ava,babel,nyc,cypress,tsup,build,eslint,prettier}.config.*',
    ],
  },
  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 5173,
    strictPort: true,
  },
  // 3. to make use of `TAURI_DEBUG` and other env variables
  // https://tauri.studio/v1/api/config#buildconfig.beforedevcommand
  envPrefix: ['VITE_', 'TAURI_'],
  build: {
    // Tauri uses Chromium on Windows and WebKit on macOS and Linux
    target: process.env.TAURI_ENV_PLATFORM == 'windows' ? 'chrome105' : 'safari15',
    // don't minify for debug builds
    minify: !process.env.TAURI_ENV_DEBUG ? 'oxc' : false,
    // produce sourcemaps for debug builds
    sourcemap: !!process.env.TAURI_ENV_DEBUG,

    rolldownOptions: {
      external: (id) => {
        if (id.startsWith('@shikijs/langs')) {
          return !id.includes('json') && !id.includes('sql');
        }
        return false;
      },
    },
  },
  worker: {
    format: 'es',
  },
});
