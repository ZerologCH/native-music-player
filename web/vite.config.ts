import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

const basePath = process.env.VITE_BASE_PATH || './';
const testSetupPath = resolve(__dirname, 'src/test-setup.ts');

export default defineConfig(({ command }) => ({
  base: basePath,
  plugins: [
    react(),
    {
      name: 'zerolog-base-font-urls',
      transform(code, id) {
        if (!id.endsWith('tokens.css')) {
          return null;
        }
        if (basePath === './') {
          // Built CSS lives in dist/assets/, alongside self-hosted Inter .woff2 files.
          // Keep /assets/ during dev server so Vite serves them from publicDir.
          if (command === 'build') {
            return code.replaceAll("url('/assets/", "url('./");
          }
          return null;
        }
        if (basePath !== '/') {
          const normalized = basePath.endsWith('/') ? basePath : `${basePath}/`;
          return code.replaceAll("url('/assets/", `url('${normalized}assets/`);
        }
        return null;
      },
    },
  ],
  build: {
    target: 'es2022',
    sourcemap: false,
    cssCodeSplit: false,
    assetsInlineLimit: 0,
  },
  test: {
    environment: 'jsdom',
    globals: true,
    ...(existsSync(testSetupPath) ? { setupFiles: ['./src/test-setup.ts'] } : {}),
    include: ['src/__tests__/**/*.test.{ts,tsx}'],
  },
}));
