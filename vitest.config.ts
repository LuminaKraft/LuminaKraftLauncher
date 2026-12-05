import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';

export default defineConfig({
    plugins: [react()],
    envDir: process.env.LK_HARNESS_ENV_DIR || false,
    define: {
        'import.meta.env.VITE_SUPABASE_URL': JSON.stringify('http://127.0.0.1:9'),
        'import.meta.env.VITE_SUPABASE_ANON_KEY': JSON.stringify('synthetic-fixture'),
    },
    test: {
        globals: true,
        environment: 'jsdom',
        setupFiles: ['./src/test/setup.ts'],
        include: ['src/**/*.{test,spec}.{js,mjs,cjs,ts,mts,cts,jsx,tsx}'],
        coverage: {
            provider: 'v8',
            reporter: ['text', 'json', 'html'],
            exclude: ['node_modules/', 'src/test/'],
        },
    },
});
