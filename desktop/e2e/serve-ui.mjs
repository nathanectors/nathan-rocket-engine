// Use Vite's server API with a private cache, so UI tests can run beside Tauri dev.
import { createServer } from 'vite';
const server = await createServer({
  cacheDir: 'node_modules/.vite-ui-tests',
  server: { host: '127.0.0.1', port: 1430, strictPort: true },
});
await server.listen();
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => void server.close().then(() => process.exit(0)));
}
