import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { fileURLToPath } from 'node:url'

const mock = (name: string) =>
  fileURLToPath(new URL(`./e2e/mocks/${name}`, import.meta.url))

export default defineConfig(({ mode }) => {
  const isE2E = mode === 'e2e'
  return {
    plugins: [vue()],
    // 开发窗口与 e2e 服务同时运行，分别保存预编译缓存，避免互相替换依赖文件。
    cacheDir: `node_modules/.vite/${mode}`,
    optimizeDeps: { include: ['@tiptap/pm/history'] },
    clearScreen: false,
    resolve: {
      alias: isE2E
        ? {
            '@tauri-apps/api/core': mock('tauri-core.ts'),
            '@tauri-apps/api/app': mock('tauri-app.ts'),
            '@tauri-apps/api/event': mock('tauri-event.ts'),
            '@tauri-apps/api/window': mock('tauri-window.ts'),
            '@tauri-apps/api/webview': mock('tauri-webview.ts'),
            '@tauri-apps/plugin-dialog': mock('tauri-dialog.ts'),
            '@tauri-apps/plugin-fs': mock('tauri-fs.ts'),
            '@tauri-apps/plugin-shell': mock('tauri-shell.ts'),
          }
        : {},
    },
    server: {
      host: '127.0.0.1',
      port: 1420,
      strictPort: true,
      watch: {
        // 编译产物和测试档案可能包含被原生进程独占的文件，不能交给源码监听。
        ignored: ['**/src-tauri/target/**', '**/.tmp/**', '**/test-results/**', '**/playwright-report/**'],
      },
      ...(isE2E
        ? {
            warmup: {
              clientFiles: ['./src/main.ts', './src/views/*.vue'],
            },
          }
        : {}),
    },
    envPrefix: ['VITE_', 'TAURI_'],
    build: {
      target: ['es2021', 'chrome100', 'safari13'],
      minify: !process.env.TAURI_DEBUG ? 'esbuild' : false,
      sourcemap: !!process.env.TAURI_DEBUG,
      rollupOptions: {
        output: {
          // 让编辑器基础库独立缓存，修改笔记界面时不必重新下载 ProseMirror。
          onlyExplicitManualChunks: true,
          manualChunks(id) {
            if (id.includes('/node_modules/prosemirror-')) return 'prosemirror'
          },
        },
        input: {
          main: fileURLToPath(new URL('./index.html', import.meta.url)),
          hud: fileURLToPath(new URL('./hud.html', import.meta.url)),
        },
      },
    },
  }
})
